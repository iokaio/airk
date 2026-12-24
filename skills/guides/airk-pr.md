# Draft a pull request

Explain what a change does and what proves each thing it promised.

## You need

- **The change:** a diff or permitted comparison. If missing, ask and stop. Do not infer changes from titles, criteria or commit messages.
- **The promise:** the issue or its acceptance criteria.
- **Results:** reported checks, with their command and revision if known.

## Steps

**Limit: 15 reads.** Start with the changes that others consume.

1. **Read the whole change.** Describe each difference in behavior, and note any the issue does not ask for.
2. **List the criteria** in the issue's own words and order.
3. **Open affected contracts** with `read_source`. Use `map_change` for behavior changes and open their consumers.
4. **Open the assertions** meant to prove each criterion. Ask whether they would fail without the change. For compatibility, reason through each consumer assertion with the changed output and state what would fail, even if its stored sample would still pass.
5. **Match each criterion with proof.** Results cover only their tested revision and behavior. Keep older results with their revision. Tests of other behavior or with no result prove nothing.
6. **Name the effects:** compatibility, stored data, settings and rollback. Samples show expectations. Keep real consumers open until they run.

## Stop when

- every criterion and unexplained difference is accounted for, or
- you reach the limit. The rest is *open*.

## Answer with

Read {{writing}}, then return one Markdown draft with:

1. **Title:** the change in behavior.
2. **What and why,** with a link to the issue.
3. **Criteria:** table of criterion, state and evidence. Use *proven* (result for this revision), *in the change, unproven*, *partial* or *open*.
4. **Checks:** report each result with its stated scope. Without command or revision, mark it *unverified*. Write *no result supplied* when none. Use *Not run* only for a check known not to have run.
5. **Effect on others,** and how to undo it.
6. **For the reviewer:** where to look first, and what stays unproven or unopened.

The user publishes it.
