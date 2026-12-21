# Draft an issue

Write a report that someone else can reproduce, fix and check without asking you.

## You need

- What went wrong, or what should change.
- The version, the input and the steps, if known.

## Steps

**Limit: 12 reads.**

1. **Separate report from proof.** Note what the user reported and any reproduction that was supplied. A report says what happened. It may not say what should have happened.
2. **Find the rule** that says what should happen. `search` for it and open it with `read_source`. If you cannot find or read it, leave the expected behavior unverified and ask for the expected value or the original.
3. **Find the implementation.** Use `search` for the behavior or exact symbol and open the statement that decides it. State what the source does. That is not a reproduction.
4. **Look for an earlier report or decision** about the same subject among the indexed documents.
5. **Give the reproduction:** version, input, steps and result. Mark each one as observed, reported or proposed.
6. **Write numbered acceptance criteria.** Each can be checked with yes or no and describes a result, not a design. Add one for behavior that must stay the same.

## Stop when

- trigger, expected behavior, observed behavior and criteria are written or marked as missing, or
- you reach the limit.

## Answer with

Read {{writing}}, then return one Markdown draft with:

1. **Title:** the wrong or missing behavior, in the words a user would search for.
2. **Problem:** who is affected, and how.
3. **Trigger, expected and observed behavior.** Cite the rule for the expected one, or label it *unverified*. Label the observed one *reported* or *reproduced*.
4. **Evidence:** citations and the reproduction steps.
5. **Acceptance criteria,** numbered.
6. **Open questions** for the user, including the reads that failed.

Do not file the issue.
