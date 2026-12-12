# Verify the phase 2 combined-read extraction

This check uses Python, Git and the repository's pinned rustfmt. Before committing the extraction, compare the working tree with its current parent, `HEAD`. For a committed extraction, pass `--after` to compare the named commit with its first parent. Use `--before` to specify the original base explicitly.

```console
python -B scripts/dev/combined-read-extraction/verify.py
python -B scripts/dev/combined-read-extraction/verify.py --after <phase-2-commit>
```

The script checks all twelve moved function declarations and their enclosing code in the snapshot, execution and delivery modules. It accounts for module visibility and Rust formatting. It also compares discovery, the dispatch prefix through Help and the error mapping as text. It writes SHA-256 digests to standard output and exits with an error on a difference. The native transport tests exercise the new invocation boundary and the routing of its four branches. No files are written.
