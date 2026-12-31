<!-- SPDX-License-Identifier: Apache-2.0 -->
# Browser tests

Run `npm test --prefix packages/admin`, or `node --test <files>` in `packages/admin` for some of them. The tests that open pages use the shared Chromium harness and need `AIRK_BROWSER` set to the absolute path of Playwright Chromium. Without it they are skipped and say so. [Browser harness](../../ui/test/README.md)

The Usage tests use the Payments study and hand-written owner reads in `usageFixture.mjs`. The VS Code Management test and the capture driver use the same fixture.

## The whole app

`shellFixture.mjs` serves the app from its sources on loopback, under the headers that ship, and answers it with replies written by hand. It holds the folders and groups of the Payments studies and refuses what the service refuses, such as a missing confirmation. `shellPageTest.mjs` opens a page of it for one test, with one browser for a whole file.

| File | What it shows |
| --- | --- |
| `address.test.mjs` | Every page has one address, and an address holds no question or folder |
| `health.test.mjs` | Each state and failure of an index has its word and its next step |
| `shell.dom.test.mjs` | The first page, the header, the appearance menu, sign-out, a stopped or replaced service |
| `admin.dom.test.mjs` | Folders, Add folder, sharing with AI agents, exclusions, removal, groups |
| `allClients.dom.test.mjs` | Agent setup for all clients: one default search location, one review of every settings file and skills folder, a save that sends only what stayed selected, a lost answer, a save that goes on after the page is left, a service that stops answering, and the test and removal of every entry |
| `openFolder.test.mjs` | Which approved folder an editor window has open: the folder itself or the deepest one that holds it |
| `skills.dom.test.mjs` | The AIRK skills in Agent setup: the choice, the review, a change, what is left alone, a lost answer, and the guides in Help. `skillsFixture.mjs` holds the replies |
| `diagnostics.dom.test.mjs` | The service, its log, storage and repair |
| `help.dom.test.mjs` | Search in the offline Help, topics, commands, and the way back |
| `r20Transport.test.mjs`, `r17Preparation.test.mjs` | One reply of the service to the page: its session, order, loss and refusals. A change with a lost reply is looked up and never sent again |

## The Workbench page

The Workbench tests open the Workbench page alone, under a small stand-in for the
shell (`workbenchPage.entry.tsx`). `evidenceFixture.mjs` holds the replies of a
healthy service, written by hand, and answers the page with them on loopback. Its
`exchange` gives one read another answer: a refusal, a reply that ends early, no
reply, or one that the test releases later. `workbenchPage.dom.test.mjs` follows
an investigation, and `workbenchStates.dom.test.mjs` covers slow, partial, empty,
refused, replaced and lost answers, and a service that is away.
`workbenchAccess.dom.test.mjs` hides, leaves and signs out of the page. While
access is checked it looks at what can be seen, read out or reached; after the
page left or signed out it looks for evidence in the document, its history and
its storage. `workbenchDetails.dom.test.mjs` covers the smaller journeys: the
far end of a relationship, the keyboard in "Where to search", the scroll place, a
saved group, and an Office file that changed or is gone. The fixture refuses what
the service refuses: a context whose scope or used folder has moved, a page
token of another request, and a path that more than one folder could hold. It
answers the question, the target, the path of a component and the part of a file
that were asked for, and `evidenceHost.test.mjs` compares its replies with the frozen contract of Rust.
Each page starts with empty storage, also when it gets the port of an earlier
one. All use the steps in
`scripts/ui-review/workbench-steps.mjs`, which a run against a real private
service uses as well. `evidenceHost.test.mjs` checks the calls that the page makes.

## A person at the page

`person.mjs` uses a page as a person does: real pointer and key events at a
human pace, on controls that are visible, enabled and uncovered. `KEY_GAP_MS`
sets the gap between key presses; it paces input and is never a wait. The helper
waits up to 15 seconds for what the page shows. Use it in every test that acts as a user. A
test must not expect a reply by its next line, and a fixed pause does not count
as waiting.

The steps in `scripts/ui-review/admin-steps.mjs` and `workbench-steps.mjs` name the controls. The [browser journey](../../../scripts/ui-review/README.md#the-browser-journey) runs the same steps against a real private service.

## The agent catalog

Run `node --test packages/admin/test/agentCatalogConsumers.test.mjs` for the
agent catalog contract and source guard. The test compares the generated rows
with hand-written capability tables for Windows, macOS and Linux. It also
checks production package and crate source for new literal agent rosters.
The reviewed list of existing occurrences can shrink as consumers adopt the
catalog. The test uses local source only and writes no artifacts.
