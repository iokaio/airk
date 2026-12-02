# Workbench loopback disclosure setting · airk.workbench.read-policy/1

The resident Workbench read owner owns the setting for one installation.
It stores workbench-records/loopback-policy-1.json in the admitted
owner-private Workbench directory, beside the independent SQLite store.
Readers must preserve absence. Missing means full_text false and
revision zero. Only the authenticated native owner control method can
change it. The dedicated operation is workbench_record_disclosure on I1.
Admin, Console and generic tool dispatch have no access to it. Publish a
complete replacement through the pinned directory.

The JSON object has exactly schema (the literal airk.workbench.read-policy/1),
full_text (boolean), and revision (unsigned JSON safe integer).
Unknown versions or malformed data refuse the read or mutation. Revision
increments on a change and does not advance for an identical apply.
The setting carries no record text, IDs, roots, digest field, or retention
deadline. It applies until replaced. The associated cursors authenticate
their own inputs separately. [Retained policy fixture](policy-v1.json)

Serializing a public response and applying a policy update use the same
service owner lock. The current setting is selected inside that lock.
Revocation invalidates continuations containing the prior revision.
The native owner exposes this warning with the setting: Local programs
running as you can read saved records when full text is enabled.
