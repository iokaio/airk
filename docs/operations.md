# Operations

## Local service and agent setup

Install the service for your platform. Create an index in **Index library**,
then choose it under **Search scope** and apply the selection.
[Installation and recovery](product/setup/service-installation.md) ·
[Index setup](product/setup/service-project-setup.md)

Incompatible old formats require a clean install. Create fresh indexes from
the original source folders, then reconnect your agents. For an old Windows
Inno installation, follow the
[clean reinstall procedure](product/setup/service-installation.md#workbench-clean-reinstall).

For portable use, extract the archive into a private, writable folder. From
that folder run `.\rk.cmd open` on Windows or `./rk open` on macOS and Linux.
Approve each source folder in AIRK Management. Use the same launcher with
`doctor` to inspect the copy and `service stop` to stop it. The portable copy
leaves PATH and login startup alone. The Linux installer provides a systemd
user unit for login startup.

For a managed installation, use **AIRK: Connect and Repair Agents**, or run:

```sh
airk agents connect --client codex --scope "$INDEX_ID"
```

Set `INDEX_ID` to the index ID from the library. You can also pass an index
set ID or name to `--scope`. The command writes the agent's entry for the
service's loopback HTTP endpoint. Restart the client's MCP session after
changing its configuration. [Agent setup](product/setup/agent-integration.md)

## Native state and index selection

Use `airk library list --all` to find catalog index IDs (the `idx_`
prefix). Use `airk projects` to find a service binding in the `project`
field. Match the source and data paths to the index you want. Job submission,
inspection and usage reporting use `--service-project`. Scoped reads use
an index ID with `--index` where the command offers it.

For CLI index creation, `airk library setup` takes `--root` and
`--data-dir` for the source and its separate storage. Use
`--index-collection` to choose a collection name explicitly. The older
`--collection` option remains for legacy registration lookup. Keep source
folders separate from AIRK's data directories.
[Source roots](product/indexing/source-roots.md)

## One-container deployment

**Build from source for advanced or self-hosted use.** AIRK 1.9 has no
published container image, and the container is not built or tested in CI. Run
`python scripts/check-container.py --image <your image>` yourself after building.
[Deployment roadmap](roadmap/deployment.md)

From the 1.9 source checkout, use Docker Compose to build and start the
service. The example uses `examples/workspaces/project-a`. Set
`AIRK_WORKSPACES` before starting Compose to use a different host folder.
Compose mounts it read-only at `/workspaces`. The container runs as a
non-root user with networking disabled and keeps its state in the named
volume mounted at `/data`.

```sh
docker compose up -d --build
docker exec airk /usr/lib/airk/airksvc __airk_role setup-interim runtime location
```

Set `CONTROL` in your shell to the reported `user_paths.state` path plus
`/control`. Wait for the health command to succeed before setting up the
index. Save the review inside the container.

```sh
docker exec airk airk service health --runtime-dir "$CONTROL"
docker exec airk mkdir -p /data/indexes
REVIEW=$(docker exec airk mktemp /tmp/airk-review.XXXXXX)
docker exec airk sh -c 'airk --service-runtime-dir "$1" --output json \
  --root /workspaces/project-a --data-dir /data/indexes/project-a \
  library setup --name project-a --index-collection project-a --watch off > "$2" && cat "$2"' \
  sh "$CONTROL" "$REVIEW"
```

Check the source, storage and collection in the review, then apply it.

```sh
docker exec airk airk --service-runtime-dir "$CONTROL" \
  library setup-apply --draft-file "$REVIEW"
```

In the apply receipt, use `receipt.request.registration.binding` for
`BINDING` and `receipt.index_id` for `INDEX_ID`. The indexing command
returns a `job.id`. Set `JOB_ID` to that value and check the job until it
succeeds. Check index readiness before looking up `authenticate`.

```sh
docker exec airk airk --service-runtime-dir "$CONTROL" --service-project "$BINDING" index
docker exec airk airk --service-runtime-dir "$CONTROL" jobs get "$JOB_ID"
docker exec airk airk --service-runtime-dir "$CONTROL" tools call airk_status --index "$INDEX_ID"
docker exec airk airk --service-runtime-dir "$CONTROL" tools call airk_symbols \
  --index "$INDEX_ID" --args '{"name":"authenticate"}'
```

The [Docker MCP template](../examples/mcp/docker.json) is for a client that
already shares the container's loopback network namespace. Use the actual
`url` from `$CONTROL/http-1/endpoint.json` and the index ID. The default
Compose setup gives host-side operators access through `docker exec`. It
publishes no MCP port to the host. `docker compose stop` and
`docker compose start` stop and restart the service while keeping its volume.

## Scheduled indexing and local inspection

Set `BINDING` and `INDEX_ID` for the index you want to manage.

```sh
airk --service-project "$BINDING" index
airk index watch on --index "$INDEX_ID"
airk index status --index "$INDEX_ID"
airk index pause --index "$INDEX_ID"
airk index resume --index "$INDEX_ID"
airk --service-project "$BINDING" inspect
airk --service-project "$BINDING" usage report --format markdown
```

The service owns the queue. Watching queues indexing after source changes.
Use `index watch status` or `index watch off` with the same index
selector to check or change the setting. Turning watching off leaves accepted
jobs in the queue. `index status` reports publication, coverage and
progress. `inspect` queues an inspection of the index and its configuration.
Use `airk jobs get "$JOB_ID"` with the returned job ID to check an outcome.
[Usage reporting](product/usage/usage-reporting.md)

## Space management

Run `airk service inventory` to check the program, data, state, cache and
log locations and sizes. The **Storage** page previews cache or closed-log
cleanup before asking for confirmation.
[Admin storage](product/setup/admin-pages.md#what-works-in-this-version)

New plain indexes can exceed configured storage quotas. Monitor index sizes and free space. A constrained Linux host can also count reclaimable file cache as used memory and report “Waiting for memory.” Restart the service or container, or increase available memory. [Quota exception](campaigns/workbench-v2/known-issues.md#storage-quotas-for-new-plain-indexes) · [Linux memory issue](campaigns/workbench-v2/known-issues.md#linux-file-cache-and-memory)

To queue index maintenance, save a request and then submit its returned
`prepared` nonce as `NONCE`:

```sh
airk service requests prepare --service-project "$BINDING" --kind maintain
airk service requests retry "$NONCE"
```

Use the returned job ID to check the outcome. If submission had an unknown
outcome, retry with the same nonce and the same service. For permanent
index removal, use the **Index library** or preview with
`airk library retire --index "$INDEX_ID"`. Retirement preserves source files.
Derived data may remain until cleanup completes.
[Index deletion and cleanup](product/setup/service-project-retirement.md)

## Recovery

Start with **AIRK: Manage Service and Recovery**, or check the CLI:

```sh
airk service status
airk service logs
airk tools call airk_diagnostics --index "$INDEX_ID"
```

Check the affected job for its phase and error details. If indexing is paused,
resume it. If a job failed, resolve any reported access or storage problem
and use `airk jobs retry "$JOB_ID"` or retry it from **Jobs and logs**.
If the index needs a full rebuild, review and confirm the maintenance plan
in **Service and recovery**. Keep the job details and logs if the fault repeats.

See [Historical AIRK 1.2 operations](history/operations-1.2.md) for the predecessor procedures.
