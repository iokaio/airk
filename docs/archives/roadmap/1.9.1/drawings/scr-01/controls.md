# SCR-01 controls

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../../../roadmap/README.md).

Every control drawn on the SCR-01 pages, what it does, and the package part that builds it.
"Exists" means the operation is in 1.9.0 and only its place or wording changes.

## Every page

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Dark switch | Changes the appearance | Exists (browser setting) | none |
| Sign out | Ends the session and shows the signed-out page | `logout()` in `session.ts`; exists, has no button today | WP-17. The plan lists it under SCR-08; it is drawn because the title bar is part of this screen |
| Overview, Jobs and logs, Service and recovery, Agents, Help | Open those pages | Existing routes | WP-21 sidebar |
| Projects | Opens the project page | New browser route `manage/projects` | WP-06; needs native admission and a recorded route decision |
| Indexes and sources | Opens the index list | Existing route | WP-21 sidebar |
| Settings | Opens the page that holds Folder defaults, Record settings and Local scoring status | Existing three pages, joined by tabs | WP-21 sidebar, WP-17 |
| Open Workbench (side menu) | One project: its `/workbench/search`. Several: the one used last, or Projects. None: Projects | Existing route; the last project is remembered in the browser | WP-06 |

## Projects

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Project selector | Chooses the project shown | `catalog.page` | WP-05, WP-06 |
| Create project, Review new project | Opens one field, then a review | `catalog.preview`, `catalog.apply` | WP-06 |
| Open Workbench | Opens this project's Search | Existing route | WP-06 |
| Refresh, Try again | Reads the list again | `catalog.page`, `indexes.status` | WP-05, WP-17 |
| Index name | Opens that index's page | Existing view | WP-17 |
| Remove…, Remove index | Reviews, then removes the index from the project | `catalog.preview` (`remove_membership`), `catalog.apply` | WP-05 |
| Add index, Review adding this index | Chooses an index, shows its folders, reviews, adds it | `catalog.page` (sources), `catalog.preview` (`set_membership`), `catalog.apply` | WP-05, WP-17 |
| Project settings, Review rename | Opens the settings page; reviews a new name | `catalog.preview` (`rename_project`), `catalog.apply` | S-030 |
| Review deletion, Delete project | Reviews, needs the project's name, deletes the project | `catalog.preview` (`delete_project`), `catalog.apply` | S-030 |
| Add a folder | Opens the Add a folder page | Existing view | WP-05 |
| Copy command | Copies `airk service start`, shown when the service cannot be reached | Clipboard | WP-17 |
| ← Payments | Returns from Project settings to the project | In the page | S-030 |
| Details | Shows identifiers, revisions and the catalog export | Already loaded data | WP-17 |

## Indexes and sources, and one index

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Filter | Narrows the loaded rows | In the page | WP-17 |
| Index name | Opens the index's page. It replaces the Open details link. An index named with `--show-index` opens the same page | Existing view; the flag is accepted and ignored today | WP-17, WP-06 |
| Open the setup guide | Opens the guide in Help | Existing Help article | WP-17 |
| ← Indexes and sources, Back to Indexes and sources | Returns to the list | Existing view | WP-17 |
| Refresh | Reads details and status together | `catalog.detail`, `indexes.status`, `indexes.progress` | WP-17 |
| Open Workbench | Opens the project that holds this index; with several, Projects | Existing route | WP-06 |
| View rebuild options, Check again (index list) | Beside the status, only when an index needs a rebuild or its service is still starting. The first opens the index's page; the second reads its status again | Existing view; `indexes.status` | S-010, WP-17 |
| Overview, Sources, Settings | Change the tab | In the page | WP-17 |
| Advanced (index Settings) | Opens the section that holds retiring the index. It replaces the Maintenance tab | In the page | S-028 |
| Project name after "Searchable in" | Opens that project on Projects | New route above | WP-05 |
| Make this folder searchable | Creates a project for the folder after a review | `catalog.preview`, `catalog.apply` | WP-05 |
| View jobs, View job | Opens Jobs and logs, or the job | `jobs.get` | WP-17 |
| Sources and exclusions table | Lists the folders and what is left out | `catalog.page` (sources), `catalog.policy_status` | WP-17 |
| Edit sources, Review source change | Opens the form; reviews the change | `catalog.source_draft`, `catalog.apply` | WP-17 |
| Browse… | Chooses a folder | `files.browse` | WP-17 |
| Remove exclusion… | Reviews and removes one exclusion | `catalog.source_draft` (`unblock_path`), `catalog.apply` | WP-17 |
| Pause indexing… | Pauses, or resumes when paused | `indexes.pause` | WP-17 |
| Stop watching… | Stops, or starts, following file changes | `indexes.watch` | WP-17 |
| Turn off… | Turns meaning-based search off or on | `indexes.prepare_configuration`, `indexes.configure` | WP-17 |
| Update the index… | Queues an update job | `jobs.enqueue` | WP-17 |
| Review rename | Reviews a new index name | `catalog.preview` (`rename_index`), `catalog.apply` | none (exists) |
| Setting to check, Check settings | In Details on the index's Settings. Reads one saved setting, with its source and any failure | `usage.document` | S-024 |
| Check what will change, Review retirement, Retire index | Under Advanced on the index's Settings. Reads the record, reviews the change, then needs the index's name. The effect on projects is unchanged | `catalog.retirement_evidence`, `catalog.source_draft` (`retire_index`), `catalog.apply` | S-028 |

## Add a folder

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Folder to index, Name, Browse… | Fill in the request. A folder sent with `--for-folder` fills both | `files.browse` | WP-05 |
| Advanced (Add a folder) | Opens the section that holds the next two rows. It opens by itself when a value inside it is refused | In the page | S-013 |
| Index storage folder, Browse… | Under Advanced. Changes where the index is stored; the review always lists it | `files.browse`, in the request | S-013 |
| Add another source folder, Remove | Under Advanced. Adds or removes a further folder | `files.browse`, in the request | S-013 |
| Watch for file changes and keep the index current | Follows file changes | In the request | none (exists) |
| Review setup | Reviews the folders, storage and project | `catalog.index_setup_draft` | WP-17 |
| Add folder | Creates the index, its project and the first job | `catalog.index_setup_apply`, which also creates the project; then `catalog.page` (memberships) to name it | WP-05 |
| Open in Workbench | Opens the new project's Search | Existing route | WP-05, WP-06 |
| Follow progress | Opens the indexing job | `jobs.get`, `indexes.progress` | WP-05 |
| Choose another folder | Returns to the form with the folder field ready | In the page | WP-17 |
| Check original request | Asks what happened to the request | `catalog.index_setup_receipt` | WP-17 |

## Settings, Folder defaults

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Refresh | Reads the saved defaults, projects and indexes again | `scope.defaults`, `catalog.page` | WP-17 |
| Edit | Loads that default into the form | In the page | WP-17 |
| Folder path, Browse… | Choose the folder | `files.browse` | WP-17 |
| Project and index boxes | Choose what the folder searches | `catalog.page` | WP-17 |
| Review folder default | Reviews, then saves the default | `scope.default` | WP-17 |
| Review removal | Reviews, then clears the default. Shown only when a saved default is selected | `scope.default` | S-056 |

## Left out because nothing real is behind it

- The After panel has no control that lacks an operation.
- A list of projects beside each index in the index list: the list read does not return it, so the project is shown on the index's own page.

## Planned steps that the finished screen replaces

- **Title-bar Workbench link (WP-06).** The After panel has one way to the Workbench in the side menu, so the title-bar link is not drawn.
- **Check local models on Add a folder.** It leaves this form. It belongs on Local scoring status (SCR-08), which has to build it there.
- **Disabled buttons.** They are drawn with muted text and a dashed outline on both screens, because today's faded fill is hard to read in the dark theme.
