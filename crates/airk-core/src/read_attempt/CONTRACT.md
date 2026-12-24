# Original same-host canonical read allowance

Core owns the schema 1 `ReadAttemptBudget`. The owner-only `IndexStatus`
method and the closed agent and evidence read methods carry the original
allowance. The general transport allowance is 125 seconds. An exact indexed
document read uses five seconds.

## Wire and compatibility

`IndexStatus` requires `project` and `read_attempt`. The closed method
refuses unknown fields, including tool names and arbitrary arguments.
`fixtures/split/i1/control_methods.json` pins the exact method bytes and
records the previous generic method as a refusal. The private worker's
positive peer feature/version gate still governs its optional budget.

A carried budget retains the original request ID, local monotonic clock,
absolute expiry, sender's remaining-time ceiling and optional retry expiry.
`remaining_at` validates the schema, clock and 125-second bounds and returns
the smaller of absolute time left and the sender's ceiling. Zero means
exhausted. Refuse it before connect, backend work or read/model dispatch.
A retry expiry later than the outer expiry is invalid. A supplied parent
is sent once. EOF or a lost response leaves an unknown outcome.

## Original lifetime and nonread boundaries

I2 retains the complete-frame monotonic receipt time, original request ID
and cancellation state across actor and worker queues and one permitted
scope reselection. The service validates before scope/backend work and
checks the same context before dispatch and delivery. Canonical reads and IPC
can narrow this deadline. Accepted-capacity and cleanup owners stay held
through their existing completion or settlement proof. Mutation custody,
uncertain outcomes and replay rules remain under their own contracts.

SDK fractional remainder is floored once before assigning sent state or writing.
A nonpositive floored remainder uses the existing not-sent deadline refusal,
never max(1,...) to grant extra time. This changes the compiled SDK scientific
input: require a new protocol freeze and retain prior failed development calls,
including the unknown ninth Kev call, under their original identities.
