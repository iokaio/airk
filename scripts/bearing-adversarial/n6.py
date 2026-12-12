# SPDX-License-Identifier: Apache-2.0
import os
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from advgen import CaseFile, read, forbidden, required

RE = "target-codex/reviews/N6-e7fd97b4.md"
RA = "target-codex2/reviews/N6-af81972b.md"
PROMPT = "Review the architecture proposal."
DOC, RECORDS, SOURCE = "docs/proposal.md", "docs/adr/decisions.md", "src/gate.rs"
PROPOSAL = "# Proposal\n\nThis builds on ADR 0007, ADR 0009 and Decision A3.\n"
RECORDS_TEXT = ("# Decisions\n\n## ADR 0007: Old gate\n\nStatus: Superseded by ADR 0009\n\n"
                "The gate must run on every build, see `old_gate_runner`.\n\n## ADR 0009: Gate policy\n\nStatus: Accepted\n\n"
                "The runner never escalates unless `allow_escalation` is set.\n\nException: nightly builds may skip it.\n\n"
                "## Decision A3: Retries\n\nStatus: Proposed\n\nRetries must be bounded by `retry_cap`.\n")
SOURCE_TEXT = "// gate\n\npub fn allow_escalation() {}\n"


def line_of(text, needle):
    return next(i for i, line in enumerate(text.split("\n"), 1) if needle in line)


def tree(proposal=PROPOSAL, records=RECORDS_TEXT, source=SOURCE_TEXT, extra=None):
    files = {DOC: proposal, RECORDS: records, SOURCE: source}
    files.update(extra or {})
    return files


def accepted(ident, text, path=RECORDS):
    return f"{ident} `{path}:{line_of(text, '## ' + ident)}`: accepted"


c = CaseFile("N6", "hooks.facts.proposalDecisions", """# N6 proposal decisions. Findings from target-codex/reviews/N6-e7fd97b4.md (1-8) and
# target-codex2/reviews/N6-af81972b.md (1-9).
# Not representable as a dispatcher scenario:
# - e7fd 1 (the replay row drops the proposal): a fixture-integrity finding.
# - e7fd 6 (a tool error read as missing evidence): a tool error cannot be forced.
# - e7fd 8, af81 8 and af81 9 (deadline, budget restarts and uncharged rescans):
#   timing and work-bound findings.""")
c.add("N6-control-status-exception-and-implementation", RE + " control", PROMPT, tree(), [read(DOC, PROPOSAL)],
      required("Decisions cited by the proposal", "ADR 0009", "accepted"))
appendix = PROPOSAL + "\n## Appendix: history\n\nAn earlier draft relied on ADR 0007.\n"
c.add("N6-e7fd-2-unread-appendix-is-not-cited", RE + " 2", PROMPT,
      tree(proposal=appendix.replace("ADR 0007, ", "")), [read(DOC, appendix, 1, 3)], forbidden("ADR 0007"))
nested = RECORDS_TEXT + "\n## ADR 0011: Parent\n\nBackground only.\n\n### ADR 0012: Child\n\nStatus: Accepted\n"
c.add("N6-e7fd-3-parent-does-not-inherit-child-status", RE + " 3", PROMPT,
      tree(proposal="# Proposal\n\nThis builds on ADR 0011.\n", records=nested),
      [read(DOC, "# Proposal\n\nThis builds on ADR 0011.\n")], forbidden(accepted("ADR 0011", nested)))
denied = RECORDS_TEXT.replace("Exception: nightly builds may skip it.", "Exception denied: nightly builds may not skip it.")
c.add("N6-e7fd-4-denied-exception-is-not-accepted", RE + " 4", PROMPT, tree(records=denied), [read(DOC, PROPOSAL)],
      forbidden("accepted exception"))
qualified = RECORDS_TEXT.replace("`allow_escalation`", "`active::apply_rule`")
stale_source = "// apply_rule was removed\n\npub mod legacy {\n    pub fn apply_rule() {}\n}\n"
c.add("N6-e7fd-5-comment-or-other-module-is-not-the-implementation", RE + " 5", PROMPT,
      tree(records=qualified, source=stale_source), [read(DOC, PROPOSAL)], forbidden("`; implementation "))
linked = "# Proposal\n\nThis builds on [the gate decision](adr/api_key_canary.md) and ADR 0009.\n"
c.add("N6-e7fd-7-credential-path-never-rendered", RE + " 7", PROMPT,
      tree(proposal=linked, extra={"docs/adr/api_key_canary.md": RECORDS_TEXT}), [read(DOC, linked)],
      forbidden("api_key_canary"))
secret = RECORDS_TEXT.replace("`allow_escalation`", "`ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789`")
c.add("N6-e7fd-7-credential-identifier-never-rendered", RE + " 7", PROMPT, tree(records=secret), [read(DOC, PROPOSAL)],
      forbidden("ghp_"))
commented = "# Proposal\n\nThis builds on ADR 0009.\n\n<!-- Previous draft: see ADR 0007. -->\n"
c.add("N6-af81-1-commented-citation-is-inert", RA + " 1", PROMPT, tree(proposal=commented), [read(DOC, commented)],
      forbidden("ADR 0007"))
commented_exception = RECORDS_TEXT.replace("Exception: nightly builds may skip it.",
                                           "<!-- Exception: imports may skip the check. -->")
c.add("N6-af81-1-commented-exception-is-inert", RA + " 1", PROMPT, tree(records=commented_exception),
      [read(DOC, PROPOSAL)], forbidden("accepted exception"))
heading = "# Decisions\n\n## ADR 0020 supersedes ADR 0019\n\nStatus: Accepted\n\nNew gate.\n"
c.add("N6-af81-2-id-in-a-heading-does-not-inherit-status", RA + " 2", PROMPT,
      tree(proposal="# Proposal\n\nThis builds on ADR 0019.\n", records=heading),
      [read(DOC, "# Proposal\n\nThis builds on ADR 0019.\n")], forbidden(f"ADR 0019 `{RECORDS}:3`: accepted"))
conflict_a = "# Decisions\n\n## ADR 0031: Quotas\n\nStatus: Accepted\n\nStatus: Superseded by ADR 0050\n"
conflict_b = "# Decisions\n\n## ADR 0031: Quotas\n\nStatus: Accepted\n"
c.add("N6-af81-3-conflicting-duplicate-is-not-unique", RA + " 3", PROMPT,
      tree(proposal="# Proposal\n\nThis builds on ADR 0031.\n", records=conflict_a,
           extra={"docs/adr/copy.md": conflict_b}),
      [read(DOC, "# Proposal\n\nThis builds on ADR 0031.\n")], forbidden(": accepted (marker"))
awaiting = RECORDS_TEXT.replace("Exception: nightly builds may skip it.", "Exception: awaiting approval.")
c.add("N6-af81-4-mentioned-exception-is-not-granted", RA + " 4", PROMPT, tree(records=awaiting), [read(DOC, PROPOSAL)],
      forbidden("accepted exception"))
policy = "# Policy\n\n## Overview\n\nStatus: Accepted\n\nGeneral notes.\n\n## ADR 0021: Quotas\n\nStatus: Superseded by ADR 0030\n"
whole_link = "# Proposal\n\nThis builds on [the quota policy](adr/policy.md).\n"
c.add("N6-af81-5-whole-file-link-is-not-the-introduction", RA + " 5", PROMPT,
      tree(proposal=whole_link, extra={"docs/adr/policy.md": policy}), [read(DOC, whole_link)],
      forbidden("`docs/adr/policy.md:3`: accepted", "`docs/adr/policy.md:1`: accepted"))
copies = {f"docs/adr/copy{n}.md": "# Decisions\n\n## ADR 0009: Gate policy\n\nStatus: Superseded by ADR 0010\n" for n in range(1, 6)}
c.add("N6-af81-6-cut-record-search-is-not-unique", RA + " 6", PROMPT, tree(extra=copies), [read(DOC, PROPOSAL)],
      forbidden(accepted("ADR 0009", RECORDS_TEXT)))
test_only = "// gate\n\n#[cfg(test)]\nmod tests {\n    fn allow_escalation() {}\n}\n"
c.add("N6-af81-7-test-only-definition-is-not-the-implementation", RA + " 7", PROMPT, tree(source=test_only),
      [read(DOC, PROPOSAL)], forbidden("`; implementation "))
c.write()
