# A6000 staging runner

`windows_job_started.ps1` admits one approved Windows scoring job. Building
and qualifying use the same staging-only group and two separate ephemeral
registrations, each with one exclusive label. Copy the reviewed hook and the existing
Windows execution guard into the checked per-attempt control directory before
starting the listener. The hook runs before the workflow checks out the
repository. It admits only the selected staging workflow, job, commit, run
and attempt on the verified interactive Windows account.

Set `AIRK_SCORING_RUNNER_JOB` to `scoring-windows-build` or
`scoring-windows-qualify`. Use a fresh `RUN-ATTEMPT-build` session and label
`airk-wb5-a6000-build` for the build. Use a fresh `RUN-ATTEMPT` session and
label `airk-wb5-a6000-qualification` for qualification. Supply the control
root, execution guard digest, and
the measured peak allocation and outstanding reservations using the runbook's
process environment. The `-BudgetOnly` invocation emits a non-secret disk
observation before setup or launch. The actual hook creates
`control/job-admission.json` exactly once after rechecking the identity,
output roots and the D: capacity floor. Preserve that small receipt when
removing the ephemeral runner's disposable session directory. After the build,
retain `work/local-scoring-runtime` in the build session until qualification
and local installer staging consume it. Complete runner deregistration
before starting the next job. Use the reviewed runbook cleanup after the
retained runtime is settled.
