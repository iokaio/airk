# AIRK native process foundations

This crate provides native process containment, opened directory and object
identity, and bounded platform commands. It has no AIRK crate dependencies.

On Windows, use `windows_owner::file_owned_by_current_token` to test the owner
of an already open file or directory with `READ_CONTROL` access. The check
compares the object's SID with the user SID and the default owner SID from
the current process token. It returns a boolean for a successful observation
or an error when the operating system cannot supply it.

When a caller already holds the object's security descriptor for a DACL check,
`CurrentTokenOwner::read` supplies the same ownership comparison.
`CurrentTokenOwner::user_sid` supplies the account SID for explicit DACL
grants. Callers define path, object type, link, and DACL requirements.

`root_identity::RootIdentity` is the native identity of one source root: its
canonical path, volume or device, file ID and creation time. `of` is the only
function that reads it, `same` the only comparison, and `canonical_bytes` the
input for digests. A creation time that the system does not support is recorded
as such, and Windows uses the older identifier only where the volume does not
support the newer query. Every other failure is returned. The module
documentation lists what each system cannot tell apart.

See the [child job contract](src/child_job/CONTRACT.md) and the
[opened directory contract](src/directory/CONTRACT.md) for those APIs.
