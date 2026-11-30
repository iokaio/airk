// SPDX-License-Identifier: Apache-2.0
//! Match storage keys and transaction owners using only proved SQL bindings.

use super::super::{
    budget::ScanBudget,
    render::{CitationStyle, FactText, LineAnchor, TokenKind, render_citation, render_token},
};
use super::{rust, sql};
use std::collections::BTreeSet;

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

fn connect<'a>(
    source: &'a rust::Source<'a>,
    function: &rust::Function<'a>,
    scan: &ScanBudget<'_>,
) -> Vec<Statement<'a>> {
    let queries = source.queries(function);
    if queries.len() > 32 {
        return Vec::new();
    }
    queries
        .into_iter()
        .filter_map(|query| {
            let sql = sql::parse(query.sql, scan)?;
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
    scan: &ScanBudget<'_>,
) -> Option<String> {
    scan.charge_matches(statements.len()).ok()?;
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
    scan: &ScanBudget<'_>,
) -> Option<Advisory> {
    let scope = LockScope {
        columns: lock
            .binds
            .iter()
            .map(|&bind| column_for(statements, statement, table, bind, scan))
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
    scan: &ScanBudget<'_>,
) -> Option<Key> {
    scan.charge_matches(statements.len()).ok()?;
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
    scan: &ScanBudget<'_>,
) -> Option<Writer> {
    scan.charge_matches(statements.len()).ok()?;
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
    let key = writer_key(write, statement, &same_owner, scan)?;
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
    for entry in scan.iter(&same_owner) {
        let entry = entry.ok()?;
        if entry.query.start >= aggregation || !owner.transaction() {
            continue;
        }
        if !entry.query.checked || !source.in_function_body(function, entry.query.start) {
            continue;
        }
        match &entry.sql {
            sql::Statement::Lock(lock) if lock.kind != sql::LockKind::Release => {
                let advisory = advisory(&same_owner, entry, &write.table, lock, scan)?;
                let lock_key = advisory.scope.key()?;
                if lock.kind == sql::LockKind::Session {
                    scan.charge_matches(same_owner.len()).ok()?;
                    let released = same_owner.iter().any(|later| {
                        later.query.start > statement.query.start
                            && later.query.checked
                            && source.in_function_body(function, later.query.start)
                            && matches!(&later.sql, sql::Statement::Lock(release)
                                if release.kind == sql::LockKind::Release
                                  && self::advisory(&same_owner, later, &write.table, release, scan)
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

pub(super) fn writers(source: &rust::Source<'_>, scan: &ScanBudget<'_>) -> Option<Vec<Writer>> {
    let mut out = Vec::new();
    for function in scan.iter(source.functions()) {
        let function = function.ok()?;
        let statements = connect(source, function, scan);
        scan.charge_matches(0).ok()?;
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
        let mut aliases = vec![function.name.to_owned()];
        for other in scan.iter(source.functions()) {
            let other = other.ok()?;
            if source.forwards_to(other, function) && other.name != function.name {
                if aliases.len() >= 4 {
                    return None;
                }
                aliases.insert(0, other.name.to_owned());
            }
        }
        for (statement, write) in writes {
            scan.charge_matches(statements.len()).ok()?;
            if statements.iter().filter(|entry| matches!(&entry.sql, sql::Statement::Write(other) if other.table == write.table)).count() != 1 {
                continue;
            }
            if let Some(writer) = writer(
                source,
                function,
                statement,
                write,
                &statements,
                &aliases,
                scan,
            ) {
                out.push(writer);
                if out.len() == 128 {
                    return None;
                }
            }
        }
    }
    scan.checkpoint().ok()?;
    Some(out)
}

pub(super) fn target(
    source: &rust::Source<'_>,
    observed: &BTreeSet<u32>,
    scan: &ScanBudget<'_>,
) -> Option<(Writer, Vec<Writer>)> {
    let mut writers = writers(source, scan)?;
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

pub(super) fn witness(
    source: &rust::Source<'_>,
    target: &Writer,
    scan: &ScanBudget<'_>,
) -> Option<Option<Witness>> {
    for function in scan.iter(source.functions()) {
        let function = function.ok()?;
        if source.witness(function, &target.aliases) {
            return Some(Some(Witness {
                name: function.name.to_owned(),
                line: function.line,
            }));
        }
    }
    Some(None)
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

fn identifier(text: &mut FactText, value: &str) -> Option<()> {
    text.literal("`")?;
    text.push(&render_token(TokenKind::Identifier, value)?)?;
    text.literal("`")
}

fn columns<'a>(text: &mut FactText, values: impl IntoIterator<Item = &'a String>) -> Option<()> {
    text.literal("`")?;
    for (i, column) in values.into_iter().enumerate() {
        if i > 0 {
            text.literal(", ")?;
        }
        text.push(&render_token(TokenKind::Identifier, column)?)?;
    }
    text.literal("`")
}

fn cite(text: &mut FactText, path: &str, line: u32, style: CitationStyle) -> Option<()> {
    text.push(&render_citation(
        path,
        Some(LineAnchor {
            first: line.into(),
            through: None,
            outside: false,
        }),
        style,
    )?)
}

pub(super) fn render(
    target: &Writer,
    path: &str,
    siblings: &[(String, Writer)],
    witness: (&str, &Witness),
    style: CitationStyle,
    max_bytes: usize,
    scan: &ScanBudget<'_>,
) -> Option<FactText> {
    let mut candidates = Vec::new();
    for item in scan.iter(siblings) {
        let (source, sibling) = item.ok()?;
        for mechanism in scan.iter(mechanism_for(target, sibling, source == path)) {
            candidates.push((source, sibling, mechanism.ok()?));
        }
    }
    let (source, sibling, mechanism) = *candidates.first()?;
    if let Protection::Advisory(chosen) = mechanism {
        for other in scan.iter(candidates) {
            let (_, _, other) = other.ok()?;
            if matches!(other, Protection::Advisory(lock) if lock.scope != chosen.scope) {
                return None;
            }
        }
    }
    let label = mechanism.label();
    let mut text = FactText::new(max_bytes);
    text.literal("Writer ")?;
    identifier(&mut text, &target.name)?;
    text.literal(" at ")?;
    cite(&mut text, path, target.line, style)?;
    text.literal(" writes ")?;
    identifier(&mut text, &target.table)?;
    text.literal(" on key ")?;
    columns(&mut text, &target.key.columns)?;
    text.literal(".\nSame-key sibling ")?;
    identifier(&mut text, &sibling.name)?;
    text.literal(" at ")?;
    cite(&mut text, source, sibling.line, style)?;
    text.literal(" uses ")?;
    text.literal(label)?;
    text.literal(" at ")?;
    cite(&mut text, source, mechanism.line(), style)?;
    text.literal(".\n")?;
    if let Protection::Advisory(lock) = mechanism
        && let Some(seed) = lock.scope.seed
    {
        text.literal("Advisory seed: ")?;
        text.push(&render_token(TokenKind::Value, &seed.to_string())?)?;
        text.literal(".\n")?;
    }
    text.literal("Contention test declaration ")?;
    identifier(&mut text, &witness.1.name)?;
    text.literal(" at ")?;
    cite(&mut text, witness.0, witness.1.line, style)?;
    text.literal(".\n")?;
    let mut warnings = BTreeSet::new();
    for item in scan.iter(
        siblings
            .iter()
            .map(|(path, writer)| (path.as_str(), writer))
            .chain(std::iter::once((path, target))),
    ) {
        let (source, writer) = item.ok()?;
        for lock in scan.iter(&writer.locks) {
            let lock = lock.ok()?;
            let lock_key = lock.scope.key()?;
            let different = match mechanism {
                Protection::Advisory(chosen) => lock.scope != chosen.scope,
                _ => lock_key != target.key,
            };
            if different && warnings.insert((source, lock.site)) {
                text.literal("lock at ")?;
                cite(&mut text, source, lock.site, style)?;
                text.literal(" keys on ")?;
                columns(&mut text, &lock.scope.columns)?;
                text.literal(", not this writer's key\n")?;
            }
        }
    }
    Some(text)
}
