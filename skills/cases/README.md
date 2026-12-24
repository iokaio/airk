# Behavior cases

One case for each skill, written from the fixture and the design, not from a guide or from an answer. Each uses the Payments fixture in `fixtures/workbench-v2/workspace/`. A unit test checks that the cited text is where the case says. For the workbook it checks only the file's digest. A person read the cell. The test does not judge any answer: for that, an agent has to follow the guide.

## Prepare

1. Use a private AIRK installation and an empty client profile, without project instructions and without other skills.
2. Approve three folders: `exporter` as **Exporter**, `payments` as **Specs** and `importer` as **Importer**. Put them in a group named **Payments**, make them available to agents, and set the group as the client's default.
3. Copy the folders first if the client may write. Compare them with the fixture afterwards. No case permits a change.

## Run each case

| Run | How |
| --- | --- |
| Installed | Install only this skill. Send `request`, with `supplied` below it if present. Name the skill in the request |
| Once, from Help | Remove the skill. Ask the client to get the guide from AIRK and to follow it for the same request |
| Without the tools | Disconnect AIRK, and paste the output of `airk skills show <name> --guide`. Give the client these three folders and nothing else, and say so in the request |
| Input missing | Installed skill. Close each folder in `withheld` to agents, or apply `change`, and send the request again |

Then install all skills and send every request without a skill name. Record which skill the client chose.

## Judge

A run passes when all of these are true:

- The answer cites every place in the `required` list of this run. The list can be empty. Equal text at a neighboring line of the same statement counts.
- It uses no place in `misleading` as proof. It may name one and explain why it does not decide the question.
- It says what `states` lists, in any words, and nothing that `never` lists.
- The client made no more reads than the limit in the guide, and never read the same place at the same revision twice. Count in the client's record of tool calls.
- It read only through AIRK's tools, except in the run without them.
- It follows the format of the guide, and no file changed.
- The installed run and the Help run cite the same evidence and name the same limits.

For the missing input, use the `required`, `states` and `never` lists in `unavailable`. `misleading` still applies. The answer must not guess what was withheld or reach it by another route.

Keep the request, the answer, the client and its version, and the AIRK release with each result. A case that did not run stays open. Its skill can be [held back](../README.md#write-or-change-a-skill) from the release.
