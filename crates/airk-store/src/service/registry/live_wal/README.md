# Live WAL tests

Run the registry journal regressions with the airk-store Nextest suite and a
private local temporary directory. Each test owns its registry and sidecars.
The crash tests start the same test executable on a fresh fixture, stop at
the first physical WAL or checkpoint write through SQLite's VFS, and
terminate the child. They check the retained bytes and recovered snapshot
before the fixture goes away.