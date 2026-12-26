# Retiring finished setup files

The native setup role retires private recovery folders after a wrapper finishes and delivers its result. The cleanup takes the saved operation, the settled native receipt and, on Windows, the wrapper completion marker. It leaves a notice about each preserved item and keeps a report beside the retained request when a deletion fails.

The Windows and Unix wrappers use the same native cleanup. The name rules are in names.rs, and records.rs handles the small records from Remove everything. See the [setup role contract](../CONTRACT.md#retiring-finished-setup-files) for ownership, completion and retry rules. Tests in the recovery module and the Windows setup journeys use isolated disposable folders. airkctl runs the same cleanup on Linux and macOS after it confirms the completed native removal receipt.
