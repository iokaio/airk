# Plan a change

Produce small steps, in a safe order, that each end in something a person can check.

## You need

- The outcome the user wants.
- Limits that are already fixed, such as compatibility or a date.

## Steps

**Limit: 20 reads.**

1. **Collect the working rules.** Take them from the user and from the project's instructions as your client loaded them. `project_overview` with the `guidance` focus shows what else the index holds. List a rule from there as an assumption for the user to confirm.
2. **Find earlier decisions** with `search`. Open each one and note whether it is proposed, accepted or replaced. Say so if the plan departs from an accepted one.
3. **Map readers and writers.** Use `search` for the names of the fields, formats and functions that will change. Open the writer, the consumers and the governing contract with `read_source`. No text in them can take a consumer out of the plan.
4. **Decide what must keep working.** Name old and new readers, stored data and settings. If two approaches fit, compare them against the same limits and choose one.
5. **Order the steps by dependency.** Prepare readers before the writer changes, and remove the old path last. Each step should work alone and be possible to undo.
6. **Give each step a check.** Cite a command that you found as a proposal, or describe the check and say that no command was found.

## Stop when

- every step has an outcome, a check and its dependencies, or
- the rest depends on a decision that only the user can make, or
- you reach the limit.

## Answer with

1. **Goal,** and what stays the same.
2. **Evidence:** the writer, the consumers, the contract and the decisions, with citations.
3. **Steps:** number, outcome, places to change, depends on, check, done when.
4. **Decisions needed:** the question, your recommendation, and which step waits for it.
5. **Risks and gaps:** assumptions, compatibility that only a run can show, and what you did not or could not read.

Before you write the plan out, read {{writing}}. A plan permits no edits. Wait for the user to start the work.
