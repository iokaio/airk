# A6000 staging runner

`windows_job_started.ps1` is the pre-job hook for the one-job Windows scoring
qualifier authorized in decision 29. Copy the reviewed hook and the existing
Windows execution guard into the checked per-attempt control directory before
starting the listener. The hook runs before the workflow checks out the
repository. It admits only the selected staging workflow, qualification job,
commit, run and attempt on the verified interactive Windows account.

Supply the approved job identity, control root, execution guard digest, and
the measured peak allocation and outstanding reservations using the runbook's
process environment. The `-BudgetOnly` invocation emits a non-secret disk
observation before setup or launch. The actual hook creates
`control/job-admission.json` exactly once after rechecking the identity,
output roots and the D: capacity floor. Preserve that small receipt when
removing the ephemeral runner's disposable session directory.
