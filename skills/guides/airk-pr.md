# Draft a pull request

Explain what a change does and what proves each thing it promised.

## You need

- **The change:** a diff, or a comparison your client may make. If you have none, ask for it and stop. Do not describe it from its title, criteria or commit message.
- **The promise:** the issue or its acceptance criteria.
- **Results:** reported checks, with their command and revision if known.

## Steps

**Limit: 15 reads.** Start with the changes that others consume.

1. **Read the whole change.** Describe each difference in behavior, and note any the issue does not ask for.
2. **List the criteria** in the issue's own words and order.
3. **Open the contracts** the change touches with `read_source`. Use `search` for names from the changed code, and open the places that consume it.
4. **Open the assertions** meant to prove each criterion. Ask whether they would fail without the change.
5. **Match each criterion with proof.** A result counts only for the revision and behavior it covered. Keep an older result with its own revision. A test without a result, or one of something else, proves nothing here.
6. **Name the effect on others:** compatibility, stored data, settings, and how to undo it. A stored sample shows an expectation. A real consumer stays open until it runs.

## Stop when

- every criterion and unexplained difference is accounted for, or
- you reach the limit. The rest is *open*.

## Answer with

Read {{writing}}, then return one Markdown draft with:

1. **Title:** the change in behavior.
2. **What and why,** with a link to the issue.
3. **Criteria:** a table with criterion, state and evidence. The states are *proven* (a result for this revision), *in the change, unproven*, *partial* and *open*.
4. **Checks:** each reported result with the scope that the user stated. Mark one without command or revision *unverified*. If nothing was said, write *no result supplied*. *Not run* is only for a check known not to have run.
5. **Effect on others,** and how to undo it.
6. **For the reviewer:** where to look first, and what stays unproven or unopened.

The user publishes it.
