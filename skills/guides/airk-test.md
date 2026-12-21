# Find what would prove it

Decide which test would demonstrate a behavior, and what the present tests really show. The result is a design. Running a test is a separate task.

## You need

- The behavior to prove, and the version or the two components it concerns.
- Results of tests that already ran, if the user has them.

## Steps

**Limit: 15 reads.**

1. **Write the claim** as one sentence with a result that can be seen.
2. **Find the rule** that says which result is right. `search` for it and open it with `read_source`. The rule gives the meaning, and the test's own input gives the exact value. Never take the expected value from the code under test.
3. **Find the tests.** Use `search` for the target name in tests, then open the most relevant assertions.
4. **Open the assertions** with `read_source`. Note what runs (the real code, a copy of its logic, a stored sample or only source text), what is compared, and whether a test runner would pick the test up. Then ask whether it would fail if the claim were false.
5. **Design the smallest missing case.** Choose an input for which the right and the wrong behavior give different results. If the claim joins two components, pass the real output of one into the other.
6. **Look for a way to run it.** Cite the command, directory and prerequisites from the project's build files or pipeline as a proposal. If they are not there, say so and ask.

## Stop when

- the claim has a test that would fail without it, or a complete design for one, or
- the rule or the code cannot be read, or
- you reach the limit.

## Answer with

1. **Verdict:** what the present tests prove, and what they do not.
2. **Present tests:** a table with test, what it runs, what it asserts, and whether it would catch the fault.
3. **Missing case:** setup, input, expected result with the rule behind it, and the wrong result it would catch.
4. **Proposed command:** exact text, directory, prerequisites and source, or *none found*.
5. **Results:** those the user supplied, with the stated scope. Mark one without command or revision *unverified*. Where nothing was said, write *no result supplied*.
