# SCR-03 controls

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../../../roadmap/README.md).

Every control drawn on the SCR-03 pages, what it does, and the package part that builds it.
"Exists" means the operation is in 1.9.0 and only its place or wording changes. The message names are the ones that the Workbench page sends to the extension.
The window around the page (title bar, side icons, tab, status bar) belongs to VS Code.

## Every page

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Dark switch | Changes the appearance | `appearance.set`, which saves the `airk.appearance` setting; exists | none |
| Project selector | Shows the project and changes it | The window's project list; exists | WP-05 |
| Choose folders for this window… | Opens the review of the folders that this window searches | `airk.management2.workspace`; exists | WP-05 |
| Search, Evidence, Context, Activity, Records | Open those pages without losing the draft | In the page; exists | WP-21 |
| Management, Help | Open those pages | `management.open`, `help`; exist | WP-21 |
| Browse files, Hide files; a folder or file in the tree | Opens the project tree; loads a folder; opens the indexed file | `tree.expand`, `tree.overview`; exist | WP-13, WP-21 |

## Search

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Search field, Search, Ctrl+K | Runs the search; Ctrl+K moves to the field. Selected editor text uses the same field | `search`, `airk.workbench2.searchSelection`; exist | WP-13 |
| Type | Passages, Code or Document facts by name | `search` with its kind | WP-13 |
| Scope | Entire project or one folder | `search`, `tree.search`; exist | WP-13 |
| Result title, Close | Opens the passage under its row; closes it | `open` with the target `source`; exists. Close is in the page | WP-10 |
| Open file | Opens the file at the cited lines. It is disabled, with the reason, when the folder is not open in this window | `open`; exists | WP-10 |
| + Add to context, In context · Remove | Adds or removes one item. A long passage says how much was kept | `context`; exists | WP-11 |
| Pin to brief | Pins the item, in the open passage only | `pin`; exists | WP-10 |
| Try again, Search again, Close (on a row) | Repeats that read or that Add; repeats the search; closes the message | As above | WP-10, WP-11 |
| Details, Raw result, Copy, Export… | Shows each index with its matches and revision, partial source outlines, scores and the raw result; copies or saves it | `evidence.export`; exists | WP-14, WP-02 |
| Details (in an opened passage, or beside its error) | Shows that passage's revision and source, or the error's technical text | Already loaded by the cited source read | WP-10, WP-02 |
| Show ordinary order, or Show scored order, beside the count | Changes between scored and ordinary order. The line "Locally scored" appears only when the results are scored | In the page; exists | WP-13 |
| Load more results | Adds the next page | `search` with the returned cursor | WP-13 |
| Index this folder | Opens Add a folder with that folder filled in | `index` with `openIndexing`; the folder is not passed today | WP-13 |
| View progress | Opens Jobs and logs for that index | `airk.management2.jobs`; exists | WP-13 |

## Setup messages

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Start service | Starts AIRK Service | `airk.serviceStart`; exists | WP-01, WP-02 |
| Try again | Repeats the search | `search`; exists | WP-02 |
| Manage Workspace Trust | Opens the VS Code trust page | `airk.manageWorkspaceTrust`; exists | WP-01 |
| Enable Native Execution | Turns that setting on | `airk.enableNativeExecution`; exists | WP-01 |
| Install AIRK Service | Starts the installation | `airk.downloadService`; exists | WP-01 |

The page names the first missing step only. The order is: trusted, native execution, installed, running, a folder indexed, folders chosen for this window.

## Agent conversation

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Collapse, Chat · draft | Hides or shows the conversation; remembered for each user | Extension state | WP-07 |
| Agent | Chooses the agent. Each entry shows its state; one that cannot run is disabled | `composer.client`; exists | WP-07 |
| Refresh agents | Looks for agents again | `composer.clients`; exists | WP-07 |
| Working folder | Chooses where the agent works; a change discards the preview | In the draft | WP-07 |
| Permission | Changes the editing level for this draft | `composer.level`; exists | WP-07 |
| Conversation, Context, Tool activity (N) | Change the view. Tool activity appears after a turn starts and holds the only list of its events. A permission request stays above the tabs | In the page | WP-07, S-106, S-107 |
| Latest …, Show all N events | Names the latest event, and how many events were refused or failed. The button opens Tool activity. If the events cannot be read, the line says so and offers Try again | The turn state the page already holds; `turn.activity` message reads the events | S-107 |
| Tool activity list | Each event once, oldest first. A refused or failed event says so in its row | The turn state the page already holds; `turn.activity` message reads the events | S-107 |
| Details under the list, Refresh | Who saw each event, its indexed version, gaps and capture limits. Refresh reads the events again | The turn state the page already holds; `turn.activity` message reads the events | none (exists), S-107 |
| Attach selected evidence | Includes or leaves out the items; the byte count follows it | `composer.context`; exists | WP-07 |
| Message | The message | `composer.prompt`; exists | none |
| Instructions and saved permission | Base instruction, skill, saving or clearing a level, the Full access acknowledgement, Manage agent profiles | `composer.skill`, `composer.saveLevel`, `composer.clearLevel`, `composer.acknowledge`, `composer.manageProfiles`; exist | WP-07 |
| Preview outgoing turn | Prepares the exact message and evidence and opens the review | `composer.preview`; exists | WP-07 |
| Details (in the review) | Shows the prepared message's receipt and digest | Already loaded by `composer.preview` | S-108 |
| Restore | Puts a removed item back; the preview must then be prepared again | `composer.item` with `restore`; exists | S-108 |
| Edit selection | Closes the review and opens the Context view | In the page; exists | S-108 |
| Back to search | Closes the review and shows the results | In the page | S-108 |
| Send | Sends the reviewed turn | `composer.send`; exists | WP-07 |
| Stop | Stops the turn | `composer.stop`; exists | WP-07 |
| Allow once, Deny | Answers the request | `composer.answer`; exists | WP-07 |
| Open Agents in Management, Copy command | Opens Agents; copies the sign-in command | `management.open`; clipboard | WP-07 |

## Left out or changed because nothing real is behind it

- **Allow sub-agents.** VS Code turns always have sub-agents off, so the disabled checkbox becomes one line in the review.
- **Billing.** The service can report only "unknown" today, so the review says Unknown.
- **+ Attach source.** It only returns to Search, which is already in view.
- **Evidence attachment limit (KB).** The review shows the limit. The control stays in the Context view (`composer.budget`), which SCR-04 owns. S-104 keeps it.
- **Curate messages.** It is shown only when earlier messages exist. That change belongs to the Evidence and Context screen (SCR-04).
- **Check turn status.** The browser needs it. In VS Code the state of a turn updates by itself.
- **Byte counts.** The drawings use sample numbers. After a preview the product counts the whole attachment, including its citation.
