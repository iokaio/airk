# Predecessor provider evidence

Owner: `../inference_provider.rs`; pure serialized observations do not prove
native ownership, barrier completion or permission to retire workers. The service
retains the actual native ownership and completion witnesses.

The embedding status reports availability, process and worker identity, model loads,
reuse, session count, observation age and the native provider status. The former
`last_embedding` route and fallback observation are removed.

## Fixed resident reference accounting

ProviderStatus and CompletionObservation bound model_references_outstanding by
actual running_outstanding plus MAX_CACHED_MODEL_RESIDENT_SLOTS, which is three.
The only cached resident the inference pool reports is the bundled MiniLM
session (`airk-inference` pool accounting adds at most one). The other two slots
held the Arbiter Focus and Context sessions, which decision 72 removed; they have
no producer, and narrowing the constant is a separate behavior change.
The addition saturates safely at the representable u64 bound. Queued plus running
still uses checked addition and must fit admitted_high_water. Callback and delivery
counts retain their original admitted-high-water bounds. Cached sessions are not
admitted queued/running jobs, so an idle cached resident remains truthful even
with no admitted work. The fixed slots grant no other model/session cache,
queue admission, resource allowance, deadline, memory or source authority.

Complete still requires closed admission and zero queued/running, callbacks,
deliveries and model references, plus the actual native barrier at the owner.
NativeFactoryNeverAllocated retains every original zero-provider requirement.
No observation can invent native completion, suppress live references or transfer
ownership. No field, wire version or persisted format changes.

Independent unit regressions cover two and three cached references, all three slots,
two running owners plus three caches, excessive references, live references under
Complete/zero-provider, saturation and queued/count overflow. Existing admission
and identity/refusal tests remain applicable. Actual service tests must settle
the execution lane and observe zero model references at completion.

These types decode retained schema-1 checkpoint provider witnesses and
historical catalog receipts. New checkpoints and catalog worker censuses
do not issue provider witnesses. The retained evidence verifies its original
identity, completion basis and worker roster under its predecessor schema.
