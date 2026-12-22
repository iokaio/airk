# Narrow down a failure

Turn a symptom into the best-supported cause and one check that could prove it wrong.

## You need

- The symptom: the exact message, the failing input, or the test and line.
- Where it comes from: the program or command that reported it, and its version. Ask for this if the cause depends on it.

## Steps

**Limit: 15 reads.**

1. **Separate the report from facts.** Note what the user saw, what you can see, and any reproduction that was supplied.
2. **Find where it is raised.** Open a test or line that the user named. Otherwise `search` for the constant part of the message, without IDs, dates and values. If nothing constant is left, for example in a comparison of two values, search for the input's field and for the expected value. Open the place with `read_source`. The closest match in the text is a lead, not the cause.
3. **Check that the input can get there.** A test with a fixed sample never sees another input. If the reported input cannot reach the place as written, say so, and say which check it would fail first if it did.
4. **Work back from the condition.** Use `related_code` to follow callers, the value and the settings read on the way. Open each step.
5. **Compare with a case that works:** a passing test, a sample or an older input. Find the first difference.
6. **Write down up to three explanations.** For each, list the evidence for and against. Drop one that contradicts an observed fact. A writer that could produce the input is a possible source, not the proven one.
7. **Design the check that could disprove the best one.** Use the smallest input that gives different results if you are right and if you are wrong.

## Stop when

- one explanation fits every observed fact and has such a check, or
- the explanations differ only in where the input came from, or in something that has to run. Ask for it, or
- you reach the limit.

## Answer with

1. **Best explanation** in one sentence, and how sure you are. Call it possible, not proven, while the origin of the input is unknown.
2. **Chain:** from the symptom back to the cause, with a citation for each step. Mark the steps that nothing proves.
3. **Against it:** evidence that does not fit, and the next best explanation.
4. **Check:** input, expected result if you are right, result if you are wrong. Say that you did not run it.
5. **Needed from the user:** the origin of the input, the command, the version or the settings.

Offer a fix only if the user asks for one.
