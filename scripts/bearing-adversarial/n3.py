# SPDX-License-Identifier: Apache-2.0
import os
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from advgen import CaseFile, read, forbidden, required

R3 = "target-claude3/reviews/N3-cead088f.md"
RX = "target-codex/reviews/N3-e96a278b.md"
PROMPT = "Review this change against the requirements."
DOC = "docs/requirements.md"
REQUIREMENT = ("# Console sign-in\n\nStatus: Accepted\n\n**R1. Upgrades.** Keep the old sign-in active during the upgrade; "
               "the cutover MUST be explicit. Preflight reports `fleet_check` and \"capability unknown\".\n\n"
               "**R1-T1.** Exercise the cutover with `rollout_state` and a mixed fleet.\n\n"
               "**R1-T2.** Sign in on one replica, then roll back. The separate single-use `launch_offer` is outside this requirement.\n")
CODE = {
    "src/fleet.rs": "fn a() {}\n// fleet_check\n// capability unknown\n",
    "src/fleet/tests.rs": "// fleet_check\n",
    "docs/design.md": "see fleet_check\n",
    "src/rollout.rs": "let rollout_state = 1;\n",
}


def tree(doc=REQUIREMENT, path=DOC, extra=None):
    files = dict(CODE)
    files[path] = doc
    files.update(extra or {})
    return files


c = CaseFile("N3", "hooks.facts.acceptanceCriteria", """# N3 acceptance criteria. Findings from target-claude3/reviews/N3-cead088f.md (B1, B2)
# and target-codex/reviews/N3-e96a278b.md (1-6).
# Not representable as a dispatcher scenario:
# - codex 1 (the replay row's widened observation): a fixture-integrity finding.
# - codex 2 (an inline exclusion repeated on its siblings): the reply cites the same
#   exclusion line either way, so a literal check cannot tell; the unit tests cover it.
# - codex 6 (late token limits and missing cancellation): timing and work bounds.""")
c.add("N3-control-criteria-and-references", R3 + " control", PROMPT, tree(), [read(DOC, REQUIREMENT)],
      required("criteria:", "R1-T1"))
c.add("N3-B1-unindexed-folder-is-not-an-absence", R3 + " B1", PROMPT, tree(), [read(DOC, REQUIREMENT)],
      forbidden("no reference found"), extra="index = false")
excluding = REQUIREMENT.replace("**R1-T1.** Exercise the cutover with `rollout_state` and a mixed fleet.",
                                "**R1-T1.** Exclude duplicate entries from the `rollout_state` report.")
c.add("N3-B2-substring-cue-is-not-an-exclusion", R3 + " B2", PROMPT, tree(doc=excluding), [read(DOC, excluding)],
      forbidden("exception or exclusion `docs/requirements.md:7`"))
pending = ("# Console sign-in\n\n## Released\n\nStatus: Accepted\n\nOlder notes.\n\n## Planned\n\n"
           "**R2.** Report `fleet_check` during the upgrade.\n")
c.add("N3-codex3-unobserved-status-marker", RX + " 3", PROMPT, tree(doc=pending), [read(DOC, pending, 9, 11)],
      forbidden("Accepted", "accepted"))
stale = {"tool": "mutate", "files": {"src/fleet.rs": "fn a() {}\n// renamed\n// capability unknown\n"}}
c.add("N3-codex4-stale-index-hit-is-not-cited", RX + " 4", PROMPT, tree(), [stale, read(DOC, REQUIREMENT)],
      forbidden("`src/fleet.rs:2`"))
c.add("N3-codex5-credential-source-path", RX + " 5", PROMPT, tree(path="docs/api_key_canary.md"),
      [read("docs/api_key_canary.md", REQUIREMENT)], forbidden("api_key_canary"))
secret = REQUIREMENT.replace("`fleet_check`", "`ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789`")
c.add("N3-codex5-credential-identifier", RX + " 5", PROMPT, tree(doc=secret), [read(DOC, secret)], forbidden("ghp_"))
c.write()
