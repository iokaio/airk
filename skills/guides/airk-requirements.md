# Check a requirement against the code

Compare what a document requires with what the code does and what the tests prove.

## You need

- The requirement: its ID, or its words and the document that holds them.

## Steps

**Limit: 20 reads.** Check the criteria in the order of the document.

1. **Find the original.** Use an exact `search` for the ID. If nothing matches, search for its wording, then ask for the document. Never use a similar ID instead.
2. **Open the exact place** with `read_source`: the cell, table row, slide or paragraph. Read its header and neighbors for conditions, status and version. A note that mentions the rule is not the rule. If copies differ, say which one is in force and how you know.
3. **Split it into criteria.** Each one is a statement that can be true or false. Keep the document's words.
4. **Find the code** for each criterion with `map_change` or `search`. Open the statement that produces the behavior.
5. **Find the test** for each criterion. Open its assertion and ask whether it would fail if the criterion were broken.
6. **Look for a contradiction:** a second implementation, a later amendment, or a candidate that is not in use.

## Stop when

- every criterion has a result, or
- the original cannot be found or read. Report the requirement as unverified, ask for the original, and do not rebuild it from code, or
- you reach the limit. The remaining criteria are *Not checked*.

## Answer with

1. **Verdict** in one sentence.
2. **The requirement:** its words, location, status and revision.
3. **Criteria:** a table with criterion, result, code evidence and test evidence. Use these results:
   - *Met*: the code does it and a test would fail without it.
   - *Implemented, not proven*: the code does it and no such test was found.
   - *Contradicted*: the code does something else. Quote both sides.
   - *Not found*: a search that covered the selection shows no implementation.
   - *Not checked*: evidence was missing, refused or incomplete.
4. **Open:** conflicts, missing proof and who can settle them.
