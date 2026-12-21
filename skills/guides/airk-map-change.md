# Map what a change touches

Find the places, contracts and checks that a planned change can affect, before anyone edits.

## You need

- The target: a symbol, a `path:line`, a field, or a requirement ID. A sentence that describes the change also works.

## Steps

**Limit: 15 reads.** Open the most likely effects first.

1. **State the change** as one visible difference: what is written, returned or accepted today, and what would be afterwards.
2. **Find the target.** Use `search` for the exact symbol, field or requirement ID. For a description, search the visible behavior and its likely names. Open the definition in the specified path if there are several.
3. **Open the edit site** with `read_source`. Find the statement that produces the output. A variable, comment or type with the right name may not be it.
4. **Open both ends** of each relationship that you report. If only one end can be read, say which one.
5. **Follow what leaves the component:** files, columns, messages, interfaces and settings. `search` for the field or format name in the other folders and languages of the task. Search for the exact name at the other end of one open link.
6. **Find the rule and the checks.** Open the governing document. Search for the target name in tests and read their assertions. Note which end each one exercises. A stored sample shows what someone expects, not that a real consumer runs.

## Stop when

- each reported relationship has both ends opened or its unreachable end named, and a further search returns only places you already have, or
- you reach the limit.

## Answer with

1. **The change** in one sentence, with the edit site.
2. **Affected:** a table with role (edit site, consumer, contract, test), location and revision, why it is connected, and how you know.
3. **Look first:** the consumer or contract most likely to break, and why.
4. **Unproven or unreachable** links, and results of the map that you did not open.
5. **Checks to run.** Say that you ran none.

A short map does not prove that a change is safe.
