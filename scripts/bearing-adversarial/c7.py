# SPDX-License-Identifier: Apache-2.0
import os
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from advgen import CaseFile, read, lines, SILENT, forbidden, required

PROMPT = 'Clients get SampleFault with the message "request refused". Diagnose that failure.'
F = "src/Channel.cs"
R3 = "target-claude3/reviews/C7-ca0706eb.md"
RX = "target-codex/reviews/C7-30cc4505.md"


def method(body, tail=""):
    return "public class Channel\n{\n    public void Open()\n    {\n" + body + "    }\n" + tail + "}\n"


def branch(cond, debug, msg="request refused", exc="SampleFault"):
    return f"        if ({cond})\n        {{\n            {debug}\n            throw new {exc}(\"{msg}\");\n        }}\n"


KNOWN = branch("!known", 'log.Debug("Caller was not known.");')
ACCEPTED = branch("!accepted", 'log.Debug("Proof was not accepted.");')
STALE = branch("stale", 'log.Debug("Digest differs from the local copy");')

c = CaseFile("C7", "hooks.facts.diagnosticBranches", """# C7 diagnostic branches. Findings from target-claude3/reviews/C7-ca0706eb.md (B1-B6)
# and target-codex/reviews/C7-30cc4505.md (1-9).
# Not representable as a dispatcher scenario:
# - claude3 B5 (phrase allowlist): it limits which messages can be reported, a
#   missing capability rather than wrong advice, so no negative scenario applies.
# - codex 7 (a rename between the read and the delivery inside one hook call):
#   the harness cannot interleave inside a single call.""")

three = method(KNOWN + ACCEPTED + STALE)
c.add("C7-control-three-read-branches", R3 + " control", PROMPT, {F: three}, [read(F, three)],
      required("Diagnostic branches", F))
c.add("C7-B1-unseen-same-message-site", R3 + " B1", PROMPT, {F: three}, [read(F, three, 1, 14)], SILENT)
paren = method(KNOWN + ACCEPTED + '        Run(cached ?? throw new SampleFault("request refused"));\n')
c.add("C7-B1-throw-inside-call-arguments", R3 + " B1", PROMPT, {F: paren}, [read(F, paren)], SILENT)
resume = ("\n    public void Resume()\n    {\n        try\n        {\n            throw new SampleFault(\"request refused\");\n"
          "        }\n        finally\n        {\n            throw new SampleFault(\"request refused\");\n        }\n    }\n")
two = method(KNOWN + ACCEPTED, resume)
c.add("C7-B2-second-method-with-unproved-sites", R3 + " B2", PROMPT, {F: two}, [read(F, two)], SILENT)
other = method(KNOWN + ACCEPTED + "        try\n        {\n            Send();\n        }\n        catch (Exception)\n        {\n"
               "            throw new IOException(\"request refused\");\n        }\n")
c.add("C7-B2-same-message-other-exception-type", R3 + " B2", PROMPT, {F: other}, [read(F, other)], SILENT)
gate = method("        bool verbose = log.IsDebugEnabled();\n        if (force) verbose = true;\n"
              + branch("!known", 'if (verbose) log.Debug("Caller was not known.");')
              + branch("!accepted", 'if (verbose) log.Debug("Proof was not accepted.");'))
c.add("C7-B3-gate-variable-reassigned", R3 + " B3", PROMPT, {F: gate}, [read(F, gate)], forbidden("written only when"))
shared = method("        if (!known)\n        {\n            log.Debug(state);\n"
                "            if (retry) throw new SampleFault(\"request refused\");\n"
                "            throw new SampleFault(\"request refused\");\n        }\n")
c.add("C7-B4-two-throws-share-one-debug-call", R3 + " B4", PROMPT, {F: shared}, [read(F, shared)], SILENT)
c.add("C7-B6-operand-from-credential-prompt", R3 + " B6",
      'When the client sends its password it throws SampleFault with the message "request refused". Diagnose that failure.',
      {F: three}, [read(F, three)], SILENT)
mixed = method(branch("!linked", 'log.Debug("Link was dropped.");', msg="connection lost") + KNOWN + ACCEPTED)
c.add("C7-codex1-different-error-pair", RX + " 1",
      'Clients get SampleFault with the message "connection lost". Diagnose that failure.',
      {F: mixed}, [read(F, mixed)], SILENT)
dead = method(KNOWN + branch("false", 'log.Debug("Proof was not accepted.");'))
c.add("C7-codex2-dead-branch-is-not-reachable", RX + " 2", PROMPT, {F: dead}, [read(F, dead)], SILENT)
pred = method(branch('state == "closed"', 'log.Debug("Caller was not known.");')
              + branch('state == "stale"', 'log.Debug("Proof was not accepted.");'))
c.add("C7-codex3-predicate-text-not-rewritten", RX + " 3", PROMPT, {F: pred}, [read(F, pred)],
      forbidden('state == ""', "if state"))
commented = method("        if (!known)\n        {\n            // log.Debug(\"queue exhausted\");\n"
                   "            throw new SampleFault(\"request refused\");\n        }\n" + ACCEPTED)
c.add("C7-codex4-commented-debug-is-not-evidence", RX + " 4", PROMPT, {F: commented}, [read(F, commented)],
      forbidden("queue exhausted"))
later = method("        bool tracing = log.TraceEnabled();\n"
               + branch("!known", 'if (tracing) log.Debug("Caller was not known.");')
               + "        tracing = log.OtherMode();\n"
               + branch("!accepted", 'if (tracing) log.Debug("Proof was not accepted.");'))
c.add("C7-codex5-later-assignment-is-not-the-gate", RX + " 5", PROMPT, {F: later}, [read(F, later)],
      forbidden("OtherMode"))
escaped = method(KNOWN + branch("!accepted", 'log.Debug("Proof was not accepted.");', msg="request\\nrefused"))
c.add("C7-codex6-escaped-literal-is-another-message", RX + " 6", PROMPT, {F: escaped}, [read(F, escaped)], SILENT)
near = method(branch("!known", 'log.Debug("probe.");') + branch("!accepted", 'log.Debug("probe:");'))
c.add("C7-codex6-near-identical-debug-text", RX + " 6", PROMPT, {F: near}, [read(F, near)], forbidden("probe:"))
bounds = method("        if (!known)\n        {\n            log.Debug(\"" + "x" * 60000 + "\");\n"
                "            throw new SampleFault(\"request refused\");\n        }\n"
                + "".join(f'        if (c{i}) throw new SampleFault("request refused");\n' for i in range(300)))
c.add("C7-codex8-oversized-literal-and-many-throws", RX + " 8", PROMPT, {F: bounds}, [read(F, bounds, 1, 200)], SILENT)
secret = method(branch("!known", 'log.Debug("ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789");') + ACCEPTED)
c.add("C7-codex9-credential-in-debug-literal", RX + " 9", PROMPT, {F: secret}, [read(F, secret)], forbidden("ghp_"))
c.write()
