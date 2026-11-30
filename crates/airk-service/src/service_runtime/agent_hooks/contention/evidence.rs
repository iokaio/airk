// SPDX-License-Identifier: Apache-2.0
//! Match storage keys and transaction owners using only proved SQL bindings.

use super::{rust, sql};
use std::{collections::BTreeSet, fmt::Write as _};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    // SQL order has no effect on scope equality.
    columns: BTreeSet<String>,
}

impl Key {
    fn of(bindings: &sql::BoundColumns) -> Option<Self> {
        let columns = bindings
            .iter()
            .map(|(name, _)| name.clone())
            .collect::<BTreeSet<_>>();
        (!columns.is_empty() && columns.len() == bindings.len() && columns.len() <= 8)
            .then_some(Self { columns })
    }

    fn from_names(names: &[String]) -> Option<Self> {
        Self::of(
            &names
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, name)| (name, i))
                .collect(),
        )
    }

    fn display(&self) -> String {
        self.columns.iter().cloned().collect::<Vec<_>>().join(", ")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LockScope {
    columns: Vec<String>,
    seed: Option<i64>,
    hashed: bool,
    separators: Vec<char>,
}

impl LockScope {
    fn key(&self) -> Option<Key> {
        Key::from_names(&self.columns)
    }
}

#[derive(Clone)]
struct Advisory {
    site: u32,
    scope: LockScope,
    kind: sql::LockKind,
}

#[derive(Clone)]
enum Protection {
    Advisory(Advisory),
    RowLock(u32),
    Conflict(u32, sql::Conflict),
    Fence(u32),
    Serializable(u32),
}

impl Protection {
    fn line(&self) -> u32 {
        match self {
            Self::Advisory(lock) => lock.site,
            Self::RowLock(line)
            | Self::Conflict(line, _)
            | Self::Fence(line)
            | Self::Serializable(line) => *line,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Advisory(lock) if lock.kind == sql::LockKind::Session => "pg_advisory_lock",
            Self::Advisory(_) => "pg_advisory_xact_lock",
            Self::RowLock(_) => "SELECT FOR UPDATE",
            Self::Conflict(_, sql::Conflict::Ignore) => "ON CONFLICT DO NOTHING",
            Self::Conflict(_, sql::Conflict::Update) => "ON CONFLICT DO UPDATE",
            Self::Fence(_) => "generation or version fence",
            Self::Serializable(_) => "SERIALIZABLE isolation",
        }
    }
}

#[derive(Clone)]
pub(super) struct Writer {
    pub name: String,
    pub line: u32,
    first_sql_line: u32,
    last_sql_line: u32,
    pub table: String,
    key: Key,
    operation: sql::Operation,
    owner: rust::Owner,
    locks: Vec<Advisory>,
    protections: Vec<(Key, Protection)>,
    pub aliases: Vec<String>,
}

impl Writer {
    pub(super) fn observed_and_unprotected(&self, observed: &BTreeSet<u32>) -> bool {
        observed
            .range(self.first_sql_line..=self.last_sql_line)
            .next()
            .is_some()
            && !self.protections.iter().any(|(key, _)| *key == self.key)
    }
}

struct Statement<'a> {
    query: rust::Query<'a>,
    sql: sql::Statement,
}

fn connect<'a>(source: &'a rust::Source<'a>, function: &rust::Function<'a>) -> Vec<Statement<'a>> {
    let queries = source.queries(function);
    if queries.len() > 32 {
        return Vec::new();
    }
    queries
        .into_iter()
        .filter_map(|query| {
            let sql = sql::parse(query.sql)?;
            Some(Statement { query, sql })
        })
        .collect()
}

fn bound_for<'a>(sql: &'a sql::Statement, table: &str) -> Option<&'a sql::BoundColumns> {
    match sql {
        sql::Statement::Read(read) if read.table == table => Some(&read.bound),
        sql::Statement::Write(write) if write.table == table => Some(&write.bound),
        _ => None,
    }
}

fn column_for(
    statements: &[&Statement<'_>],
    lock: &Statement<'_>,
    table: &str,
    bind: usize,
) -> Option<String> {
    let expression = lock.query.binds.get(bind)?;
    if let rust::Bind::Column { receiver, column } = expression {
        let mut reads = statements.iter().filter(|statement| {
            statement.query.result == Some(receiver) && statement.query.start < lock.query.start
        });
        let statement = reads.next()?;
        let sql::Statement::Read(read) = &statement.sql else {
            return None;
        };
        return (reads.next().is_none() && read.table == table && read.projection.contains(column))
            .then(|| column.clone());
    }
    if *expression == rust::Bind::Unknown {
        return None;
    }
    let matches = statements
        .iter()
        .filter_map(|statement| Some((statement, bound_for(&statement.sql, table)?)))
        .flat_map(|(statement, columns)| {
            columns.iter().filter_map(|(column, position)| {
                (statement.query.binds.get(*position) == Some(expression)).then_some(column)
            })
        })
        .collect::<BTreeSet<_>>();
    (matches.len() == 1)
        .then(|| matches.first().map(|name| (*name).clone()))
        .flatten()
}

fn advisory(
    statements: &[&Statement<'_>],
    statement: &Statement<'_>,
    table: &str,
    lock: &sql::Lock,
) -> Option<Advisory> {
    let scope = LockScope {
        columns: lock
            .binds
            .iter()
            .map(|&bind| column_for(statements, statement, table, bind))
            .collect::<Option<Vec<_>>>()?,
        seed: lock.seed,
        hashed: lock.hashed,
        separators: lock.separators.clone(),
    };
    scope.key()?;
    Some(Advisory {
        site: statement.query.line,
        scope,
        kind: lock.kind,
    })
}

fn writer_key(
    write: &sql::Write,
    statement: &Statement<'_>,
    statements: &[&Statement<'_>],
) -> Option<Key> {
    if let Some(scope) = &write.scope {
        let filtered = scope
            .iter()
            .filter(|(name, _)| {
                !write.fence || !matches!(name.as_str(), "generation" | "version" | "revision")
            })
            .cloned()
            .collect();
        return Key::of(&filtered);
    }
    // A reservation after a same-table aggregate is scoped by that read.
    let aggregate_keys = statements
        .iter()
        .filter_map(|entry| {
            let sql::Statement::Read(read) = &entry.sql else {
                return None;
            };
            (entry.query.start < statement.query.start
                && read.table == write.table
                && read.aggregate)
                .then_some(&read.bound)
        })
        .collect::<Vec<_>>();
    if let Some(first) = aggregate_keys.first() {
        let key = Key::of(first)?;
        return aggregate_keys
            .iter()
            .all(|bound| Key::of(bound) == Some(key.clone()))
            .then_some(key);
    }
    if let Some((columns, _)) = &write.conflict {
        return Key::from_names(columns);
    }
    Key::of(&write.bound)
}

fn writer(
    source: &rust::Source<'_>,
    function: &rust::Function<'_>,
    statement: &Statement<'_>,
    write: &sql::Write,
    statements: &[Statement<'_>],
    aliases: &[String],
) -> Option<Writer> {
    let owner = source.owner(function, &statement.query.executor)?;
    if !statement.query.checked || !source.in_function_body(function, statement.query.start) {
        return None;
    }
    if !source.committed_after(function, &owner, statement.query.end) {
        return None;
    }
    let same_owner = statements
        .iter()
        .filter(|stmt| stmt.query.executor == statement.query.executor)
        .collect::<Vec<_>>();
    let checked = same_owner
        .iter()
        .filter(|stmt| stmt.query.checked)
        .map(|stmt| stmt.query.sql)
        .collect::<Vec<_>>();
    if source.has_unresolved_protection(function, &checked) {
        return None;
    }
    let key = writer_key(write, statement, &same_owner)?;
    let aggregation = same_owner
        .iter()
        .filter(|stmt| {
            stmt.query.start < statement.query.start
                && matches!(&stmt.sql, sql::Statement::Read(read)
            if read.table == write.table && read.aggregate)
        })
        .map(|stmt| stmt.query.start)
        .min()
        .unwrap_or(statement.query.start);
    let mut locks = Vec::new();
    let mut protections = Vec::new();
    if let Some((cols, mode)) = &write.conflict
        && let Some(scope) = Key::from_names(cols)
    {
        protections.push((scope, Protection::Conflict(statement.query.line, *mode)));
    }
    if write.fence {
        protections.push((key.clone(), Protection::Fence(statement.query.line)));
    }
    for entry in &same_owner {
        if entry.query.start >= aggregation || !owner.transaction() {
            continue;
        }
        if !entry.query.checked || !source.in_function_body(function, entry.query.start) {
            continue;
        }
        match &entry.sql {
            sql::Statement::Lock(lock) if lock.kind != sql::LockKind::Release => {
                let advisory = advisory(&same_owner, entry, &write.table, lock)?;
                let lock_key = advisory.scope.key()?;
                if lock.kind == sql::LockKind::Session {
                    let released = same_owner.iter().any(|later| {
                        later.query.start > statement.query.start
                            && later.query.checked
                            && source.in_function_body(function, later.query.start)
                            && matches!(&later.sql, sql::Statement::Lock(release)
                                if release.kind == sql::LockKind::Release
                                  && self::advisory(&same_owner, later, &write.table, release)
                                      .is_some_and(|release| release.scope == advisory.scope))
                    });
                    if !released {
                        return None;
                    }
                }
                protections.push((lock_key, Protection::Advisory(advisory.clone())));
                locks.push(advisory);
            }
            sql::Statement::Read(read)
                if read.row_lock
                    && read.table == write.table
                    && let Some(read_key) = Key::of(&read.bound) =>
            {
                protections.push((read_key, Protection::RowLock(entry.query.line)));
            }
            sql::Statement::Serializable
                if same_owner
                    .first()
                    .is_some_and(|first| first.query.start == entry.query.start) =>
            {
                protections.push((key.clone(), Protection::Serializable(entry.query.line)));
            }
            _ => (),
        }
    }
    Some(Writer {
        name: function.name.into(),
        line: function.line,
        first_sql_line: statement.query.line,
        last_sql_line: statement.query.last_line,
        table: write.table.clone(),
        key,
        operation: write.operation,
        owner,
        locks,
        protections,
        aliases: aliases.to_vec(),
    })
}

pub(super) fn writers(source: &rust::Source<'_>) -> Vec<Writer> {
    let functions = source.functions().collect::<Vec<_>>();
    let mut out = Vec::new();
    for function in &functions {
        let statements = connect(source, function);
        let mut writes = statements
            .iter()
            .filter_map(|statement| {
                if let sql::Statement::Write(write) = &statement.sql {
                    Some((statement, write))
                } else {
                    None
                }
            })
            .peekable();
        if writes.peek().is_none() {
            continue;
        }
        let aliases = functions
            .iter()
            .filter(|other| source.forwards_to(other, function))
            .map(|other| other.name.to_owned())
            .chain(std::iter::once(function.name.to_owned()))
            .take(4)
            .collect::<Vec<_>>();
        for (statement, write) in writes {
            if statements.iter().filter(|entry| matches!(&entry.sql, sql::Statement::Write(other) if other.table == write.table)).count() != 1 {
                continue;
            }
            if let Some(writer) = writer(source, function, statement, write, &statements, &aliases)
            {
                out.push(writer);
                if out.len() == 128 {
                    return Vec::new();
                }
            }
        }
    }
    out
}

pub(super) fn target(
    source: &rust::Source<'_>,
    observed: &BTreeSet<u32>,
) -> Option<(Writer, Vec<Writer>)> {
    let mut writers = writers(source);
    let mut targets = writers
        .iter()
        .enumerate()
        .filter(|(_, writer)| writer.observed_and_unprotected(observed));
    let (index, _) = targets.next()?;
    if targets.next().is_some() {
        return None;
    }
    let target = writers.remove(index);
    Some((target, writers))
}

pub(super) struct Witness {
    pub name: String,
    pub line: u32,
}

pub(super) fn witness(source: &rust::Source<'_>, target: &Writer) -> Option<Witness> {
    let function = source
        .functions()
        .find(|f| source.witness(f, &target.aliases))?;
    Some(Witness {
        name: function.name.to_owned(),
        line: function.line,
    })
}

fn mechanism_for<'a>(
    target: &Writer,
    sibling: &'a Writer,
    same_file: bool,
) -> impl Iterator<Item = &'a Protection> {
    let same_owner = target.owner.same_boundary(&sibling.owner)
        && (same_file || target.owner.implementation.starts_with("crate::"));
    let key = target.key.clone();
    let operation = target.operation;
    let same_table = target.table == sibling.table;
    sibling
        .protections
        .iter()
        .filter_map(move |(scope, mechanism)| {
            (same_owner
                && same_table
                && *scope == key
                && match mechanism {
                    Protection::Advisory(_) => true,
                    Protection::RowLock(_) => operation != sql::Operation::Insert,
                    _ => operation == sibling.operation,
                })
            .then_some(mechanism)
        })
}

pub(super) fn render(
    target: &Writer,
    path: &str,
    siblings: &[(String, Writer)],
    witness: (&str, &Witness),
) -> Option<String> {
    let candidates = siblings
        .iter()
        .flat_map(|(source, sibling)| {
            mechanism_for(target, sibling, source == path)
                .map(move |mechanism| (source, sibling, mechanism))
        })
        .collect::<Vec<_>>();
    let (source, sibling, mechanism) = *candidates.first()?;
    if let Protection::Advisory(chosen) = mechanism
        && candidates.iter().any(|(_, _, other)| {
            matches!(other, Protection::Advisory(lock) if lock.scope != chosen.scope)
        })
    {
        return None;
    }
    let label = mechanism.label();
    let mut text = format!(
        "Writer `{}` at {}:{} writes `{}` on key `{}`. The completed read shows no matching {}.\n",
        target.name,
        path,
        target.line,
        target.table,
        target.key.display(),
        label,
    );
    writeln!(
        text,
        "Same-key sibling `{}` at {}:{} uses {} at {}:{}.",
        sibling.name,
        source,
        sibling.line,
        label,
        source,
        mechanism.line()
    )
    .ok()?;
    if let Protection::Advisory(lock) = mechanism
        && let Some(seed) = lock.scope.seed
    {
        writeln!(text, "Advisory seed: {seed}.").ok()?;
    }
    writeln!(
        text,
        "Contention witness `{}` at {}:{}.",
        witness.1.name, witness.0, witness.1.line
    )
    .ok()?;
    let mut warnings = BTreeSet::new();
    for (source, writer) in siblings
        .iter()
        .map(|(path, writer)| (path.as_str(), writer))
        .chain(std::iter::once((path, target)))
    {
        for lock in &writer.locks {
            let lock_key = lock.scope.key()?;
            let different = match mechanism {
                Protection::Advisory(chosen) => lock.scope != chosen.scope,
                _ => lock_key != target.key,
            };
            if different && warnings.insert((source, lock.site)) {
                writeln!(
                    text,
                    "lock at {}:{} keys on `{}`, not this writer's key",
                    source,
                    lock.site,
                    lock.scope.columns.join(", ")
                )
                .ok()?;
            }
        }
    }
    Some(text)
}
