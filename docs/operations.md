# Operations

## Local service and agent setup

Install the service for your platform and add a folder in Admin under **Folders**. Use **Where to search** in Workbench to select a folder, group or part of a folder. [Installation and recovery](product/setup/service-installation.md) · [Folder setup](product/setup/service-project-setup.md)

For portable use, follow the [portable instructions](../installers/guide/installation.md#use-the-portable-zip) to extract and open the copy from a private folder. To inspect or stop that copy, use the same launcher with `doctor` or `service stop`. Setup refuses retired portable registrations while preserving the extracted copy. [Retired registration recovery](product/setup/service-installation.md#retired-portable-registrations)

For an agent, first share the folder in Admin or via `airk folder edit <folder> --mcp on`. Open **Agent setup** or review an entry with `airk mcp connect codex --in <folder-or-group>`. After saving, reload the client. [Agent setup](product/setup/agent-integration.md)

## Native state and index selection

Use `airk folder list` to find folder names and IDs, and `airk group list` to see groups. The read commands accept a folder or group via `--in`. Add a folder with `airk folder add <path> --name <name>`, and review its storage and watching choices before approving.

## One-container deployment

AIRK 1.10 does not run inside a Docker container. Install it on native Ubuntu or in Ubuntu under WSL. [Container limits](releases/known-issues.md)

**AIRK 1.9 container procedure.** The commands in this section are for the 1.9 source checkout. AIRK 1.9 has no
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

Pass the folder name or ID through `--in`.

```sh
airk index status --in "$FOLDER"
airk index watch on --in "$FOLDER"
airk index refresh --in "$FOLDER"
airk index pause --in "$FOLDER"
airk index resume --in "$FOLDER"
airk job show "$JOB_ID"
```

The service owns the queue and starts updates when it sees saved changes in watched folders. Use `airk job list` to get current job IDs. For agent call counts, open [**Usage**](product/usage/usage-reporting.md) in Admin.

## Space management

In Admin, open **Folders → Removed folders → Review the stored index** and select **Review and delete** to purge a removed folder's stored index. **Diagnostics → Storage** shows service locations and provides cache and closed-log cleanup. `airk folder remove "$FOLDER" --preview` previews removing a folder from the library, with its files and stored index preserved. After applying that review, `airk index purge --in "$FOLDER" --preview` previews deleting the removed folder's stored index and per-folder usage counts. Use the reviewed request ID and the requested name to apply the chosen action. [Removal and purge](product/setup/service-project-retirement.md)

## Recovery

Start with **Diagnostics** in Admin or check the service from a terminal.

```sh
airk doctor
airk service status
airk service logs
```

Check the job for its error details. Resolve any access or storage problem before refreshing the index again. When the index needs a full rebuild, run `airk index rebuild --in "$FOLDER" --preview` to check available and required disk space. Run `airk index rebuild --in "$FOLDER"` to start the rebuild.

See [Historical AIRK 1.2 operations](history/operations-1.2.md) for the predecessor procedures.
