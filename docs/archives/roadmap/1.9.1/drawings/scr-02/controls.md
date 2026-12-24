# SCR-02 controls

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../../../roadmap/README.md).

Every control drawn on the SCR-02 pages, what it does, and the package part that builds it.
"Exists" means the operation is in 1.9.0 and only its place or wording changes.

## Every page

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Dark switch | Changes the appearance | Exists (browser setting) | none |
| Project selector | Shows the project and changes it at once. If a message, evidence or a running agent would be left behind, one line names it and offers Open in a new tab, Switch and discard (or Switch anyway) and Stay here | `catalog.page`, `project.describe`, existing project route | WP-05 |
| Search, Evidence, Context, Activity, Records | Open those pages without losing the draft | Workbench routes | WP-21 rail, WP-16 routes |
| Management, Help | Open those pages | Existing routes | WP-21 rail |
| Browse files, Hide files; a folder or file in the tree | Opens the project tree; loads a folder; opens the indexed file in view. A badge appears only on an index that needs attention | Existing tree reads | WP-13, WP-21 |
| Search, Manage, Jobs (under an index in the tree) | Searches that index; opens it in Management; opens its logs | Existing routes | none (exists) |
| Find unindexed folders…, Index this folder, Close | Checks the project's folders when asked, and names each one that is not indexed above the results | `missingFolders` read; Management route with `root` | WP-13 |
| Opened file: Search inside this file, Show more lines, From line, To line, + Add lines to context, Details, Close | Shows the indexed file 200 lines at a time; adds the lines chosen | `airk_read_file`, `airk_file_info` | WP-13, S-069 |

## Search

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Search field, Search, Ctrl+K | Runs the search; Ctrl+K moves to the field | `search.call` | WP-13 |
| Type | Passages, Code or Document facts by name | `airk_search`, `airk_find_code`, `airk_document_facts` | WP-13 |
| Scope | Entire project or one index | Index list in the request | WP-13 |
| Result title, Close | Opens the passage under its row; closes it | Cited source read | WP-10 |
| + Add to context, In context · Remove | Adds or removes one item | Cited source read, then the draft | WP-11 |
| Pin to brief | Pins the item, in the open passage only | Draft item `pinned` | WP-10 |
| Try again, Search again (on a row) | Repeats that read; repeats the search | As above | WP-10, WP-02 |
| Details, Raw result, Export… (under the count) | Shows each index with its indexed version, state and matches, partial source outlines, scores and the raw result. Export… opens the format, the rows, Copy and Save | Already loaded data; export exists | WP-14, WP-02 |
| Details (in an opened passage, or beside its error) | Shows that passage's revision and source, or the error's technical text | Already loaded by the cited source read | WP-10, WP-02 |
| Show ordinary order, or Show scored order, beside the count | Changes between scored and ordinary order. The line "Locally scored" appears only when the results are scored | In the page; exists | WP-13 |
| Load more results | Adds the next page | `search.call` with the returned cursor | WP-13 |
| Index this folder | Opens Add a folder with that folder filled in | Management route with `root` | WP-13 |
| View progress | Opens Jobs and logs for that index | Management route | WP-13, WP-16 |
| Try again, Copy command (page) | Repeats the search; copies `airk service start` | `search.call`; clipboard | WP-02, WP-01 |
| Add a folder, Open this project in Management | Open those Management pages | Management routes | WP-01, WP-05 |

## Agent conversation

| Control | What it does | Operation | Package part |
| --- | --- | --- | --- |
| Collapse, Chat (with “draft”, “running” or “permission requested”) | Hides or shows the conversation; remembered for each user | Browser setting | WP-07 |
| Agent | Chooses the agent. Each entry shows its state. Only one that is not available is disabled. One that is not signed in can be chosen, and its sign-in command appears | `workbench.capabilities` | WP-07 |
| Refresh agents, Check again | Looks for agents and the helper again | `workbench.capabilities` | WP-07 |
| Working folder | Chooses where the agent works; a change discards the preview | In the draft | WP-07 |
| Permission | Changes the editing level for this draft | `workbench.permission.review` | WP-07 |
| Conversation, Context, Tool activity (N) | Change the view. Tool activity appears after a turn starts and holds the only list of its events. A permission request stays above the tabs | In the page | WP-07, S-106, S-107 |
| Latest …, Show all N events | Names the latest event, and how many events were refused or failed. The button opens Tool activity. If the events cannot be read, the line says so and offers Try again | `workbench.turn.read`; `search.call` `trail_query` for the events | S-107 |
| Tool activity list | Each event once, oldest first. A refused or failed event says so in its row | `workbench.turn.read`; `search.call` `trail_query` for the events | S-107 |
| Details under the list, Refresh | Who saw each event, its indexed version, gaps and capture limits. Refresh reads the events again | `workbench.turn.read`; `search.call` `trail_query` for the events | none (exists), S-107 |
| Attach selected evidence | Includes or leaves out the items; before a preview the line gives the bytes of selected text; after it, the bytes that will be sent, as the service counted them; switched off, 0 bytes will be sent | Draft `context_enabled` | WP-07 |
| Message | The message | Draft `prompt` | none (exists) |
| Instructions and saved permission | Base instruction, activity skill, saving or clearing a level, the Full access acknowledgement, Manage agent profiles | `workbench.permission.update`; the draft | WP-07 |
| Preview outgoing turn | Prepares the exact message and evidence and opens the review, which takes the place of the results | `workbench.prepare_turn` | WP-07 |
| Details (in the review) | Shows the prepared message's receipt and digest | Already loaded by `workbench.prepare_turn` | S-108 |
| Restore | Puts a removed item back; the preview must then be prepared again | In the draft; exists as Restore removed item | S-108 |
| Edit selection | Closes the review and opens the Context view | In the page; exists | S-108 |
| Back to search | Closes the review and shows the results | In the page | S-108 |
| Send | Sends the reviewed turn | Existing send operation | WP-07 |
| Stop, Check turn status | Stops the turn; reads its state | Existing turn operations | WP-07 |
| Allow once, Deny | Answers the request | Existing permission answer | WP-07 |
| Copy command | Copies the command shown | Clipboard | WP-07 |
| Open Agents in Management | Opens Agents | Management route | WP-07 |

## Left out or changed because nothing real is behind it

- **Allow sub-agents.** No browser operation sets it. The review says that the terminal Workbench can.
- **Billing.** The planned change is to show the billing route that the service reports. The service can report only "unknown" today (`WorkbenchBilling` has one value), so the review says Unknown.
- **+ Attach source.** In the browser it only returns to Search, which is already in view.
- **Curate messages.** It is shown only when earlier messages exist. That change belongs to the Evidence and Context screen (SCR-04).
