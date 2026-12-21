# Review a change

Find what a change breaks or leaves unproven, beyond the lines it edits. Report it. Do not fix it.

## You need

- **The change:** a diff, a comparison your client may make, or the changed files and lines. If you have none, ask for it. You may describe how the code behaves now, but call the change itself unreviewed.
- **The intent:** a requirement, an issue or a sentence from the user. Without it, use the present behavior and contracts, and say so.

## Steps

**Limit: 20 reads.** Start with the changes that leave their component.

1. **Establish what changed.** For each symbol, format, default or setting, write the old and the new behavior.
2. **Find the rule.** `search` for the requirement ID or the field, and open the governing text with `read_source`. A code comment is a lead, not the rule.
3. **Follow both sides.** Use `search` for exact names from the changed code. Open the consumers, contracts and tests outside the diff. Search the other folders and languages of the task for the field or format name. Search for the exact name at the other end of one open link.
4. **Look for silent changes.** A new meaning with the same type, name or number of columns passes the compiler and shape checks. Also check defaults, errors, units, dates, stored data and versions.
5. **Read the assertions.** Ask which wrong result would make each test fail. A test that reads source text, a copy of the logic or a stored sample does not run the changed pair. A sample shows an expectation, so predict which assertion the new output would fail, and leave the real consumer open.
6. **Challenge each finding.** Look for a guard, a version switch, another caller or a newer decision that would make it wrong. Drop a finding that fails, and state the doubt in one that stays.

## Stop when

- each changed behavior has a checked consumer or a named gap, or
- the change cannot be obtained, or
- you reach the limit. Put the rest under *Not checked*.

## Answer with

1. **Result:** what you reviewed, against what, and the most serious consequence.
2. **Defects,** worst first. For each: what breaks and for whom, evidence at both ends, what you looked for that could disprove it, and a remedy.
3. **Test gaps,** apart from defects: the missing case, the smallest input and the expected result.
4. **Not checked:** missing inputs, refused or unopened places, incomplete searches and tests without a supplied result.

If you find no defect, say what you examined. That does not prove that the change is safe.
