# Counts of agent calls

One small SQLite database of the service, `agent-usage-1.sqlite3`, beside the
registry (Decision 191). It says how often each agent program called each AIRK
tool, for each indexed folder. The service decides [what counts as a
call](../../../../airk-service/src/service_runtime/CONTRACT.md#counts-of-agent-calls-decision-191).

## What is stored

| Table | Columns | Rule |
|---|---|---|
| `label` | `name`, `first_day` | One row. The name is `airk.agent-usage/1`. |
| `calls` | `day`, `agent`, `tool`, `folder`, `calls`, `failed` | One row for each day, agent, tool and folder. An empty `folder` is the agent's own total. |
| `losses` | `day`, `cause` | A day whose counts can be too low. |

A day is the number of days since 1970-01-01 in UTC. An agent is a name of the
closed list `ClientFamily`, a tool a name of the agent catalog and a folder the
ID of its index. There is no question, path, file name, argument, result or time
of day, and no place for one. Folder rows never add up to a total, because one
call can use several folders.

`first_day` is the first day whose counts are all here. A reader shows a shorter
period than 30 days with it.

## Rules

- **One transaction.** A batch is saved whole or not at all. After a stop during a
  write, SQLite restores the counts from before that batch.
- **Thirty days.** Each save deletes older days. The service saves at least once a
  day while it runs. A day after tomorrow can only come from a wrong clock and is
  deleted as well.
- **A clock that goes back.** Tomorrow's row stays, so a clock that is put back over
  midnight loses nothing. A read ends with the present day. When the clock goes
  back to before `first_day`, coverage starts again on that day.
- **Purge.** The rows of the folder are deleted in the transaction of the batch, and
  SQLite overwrites them (`secure_delete`). The totals of the agents stay.
- **Damage.** Only SQLite's own `corrupt` or `not a database` is damage. The file is
  then renamed to `agent-usage-1.damaged.sqlite3` in place of an earlier copy, a
  new one begins and its first day has the cause `file_replaced`. A copy cannot be
  searched for a folder, so the next purge deletes it. Otherwise it ends after 30
  days or when its timestamp is beyond tomorrow.
- **Busy, full or refused.** The operation fails and changes nothing. A lock of
  another program is awaited for 2 s.
- **Another version.** A file without this label, or with other tables, stays
  byte for byte. AIRK inspects the label through a read-only connection before
  opening it for writes. Version 1 uses a rollback journal. AIRK leaves WAL
  databases, later SQLite file formats and their sidecars untouched. An empty
  file with a hot journal is also preserved as another version because the
  main file does not establish the store label. Nothing is counted while
  another version is there.
- **Access.** The state folder is private to the account. The file is opened only
  when that account owns it and no link leads to it. The same check covers a
  rollback journal before SQLite can replay it.

The label is the version. A change of the tables or of a meaning needs a new
label and a new file name.

Tests: `agent_usage/tests.rs`.
