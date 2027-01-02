use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{ErrorKind, Read},
    path::Path,
    time::Duration,
};

use anyhow::{Context, ensure};
use rusqlite::{
    Connection, OpenFlags,
    backup::Backup,
    hooks::{AuthAction, AuthContext, Authorization},
};
use tempfile::NamedTempFile;

use super::database::MIGRATIONS;

pub fn import_d1(input: &Path, target: &Path) -> anyhow::Result<()> {
    for suffix in ["", "-journal", "-wal", "-shm"] {
        let mut path = target.as_os_str().to_os_string();
        path.push(suffix);
        match Path::new(&path).symlink_metadata() {
            Ok(_) => anyhow::bail!("the target or a SQLite sidecar already exists"),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    let parent = target.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut magic = [0; 16];
    File::open(input)?.read_exact(&mut magic)?;
    let sql = (magic != *b"SQLite format 3\0").then(|| sql_to_sqlite(input, parent)).transpose()?;
    let mut source =
        Connection::open_with_flags(sql.as_ref().map_or(input, |file| file.path()), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    // Keep the counts and backup on one snapshot, including any committed rows in the source WAL.
    let source = source.transaction()?;
    let version = migration_version(&source)?;
    let expected = counts(&source).map_err(|error| redacted("cannot count source rows", error))?;

    let staged = NamedTempFile::new_in(parent)?;
    let mut copy = Connection::open(staged.path())?;
    Backup::new(&source, &mut copy)?.run_to_completion(128, Duration::from_millis(10), None)?;
    copy.pragma_update(None, "journal_mode", "DELETE")?;
    copy.pragma_update(None, "user_version", version)?;
    check(&copy)?;
    check_schema(&copy, version)?;
    let actual = counts(&copy).map_err(|error| redacted("cannot count destination rows", error))?;
    ensure!(actual == expected, "source and destination table counts differ");
    copy.close().map_err(|(_, error)| error)?;
    staged.as_file().sync_all()?;
    staged.persist_noclobber(target).map_err(|error| error.error).context("cannot publish the verified database")?;
    let rows: u64 = actual.iter().map(|(_, rows)| rows).sum();
    println!(
        "Imported {} tables, {rows} rows, migration {version}. Row counts match. Integrity and foreign keys OK.",
        actual.len()
    );
    Ok(())
}

fn sql_to_sqlite(input: &Path, parent: &Path) -> anyhow::Result<NamedTempFile> {
    let dump = fs::read_to_string(input)?;
    let file = NamedTempFile::new_in(parent)?;
    let mut conn = Connection::open(file.path())?;
    conn.pragma_update(None, "foreign_keys", false)?;
    conn.authorizer(Some(|context: AuthContext<'_>| match context.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } => Authorization::Deny,
        _ => Authorization::Allow,
    }))?;
    conn.execute_batch(&dump).map_err(|error| redacted("cannot load D1 SQL", error))?;
    ensure!(conn.is_autocommit(), "the SQL dump ends inside a transaction");
    // The full D1 dump inserts the virtual table into sqlite_schema. Opening it again loads that definition.
    conn.close().map_err(|(_, error)| error)?;
    Ok(file)
}

fn migration_version(conn: &Connection) -> anyhow::Result<usize> {
    let mut query =
        conn.prepare("SELECT name FROM d1_migrations ORDER BY id").context("missing D1 migration history")?;
    let names = query.query_map([], |row| row.get::<_, String>(0))?;
    let mut version = 0;
    for (index, name) in names.enumerate() {
        let name = name.map_err(|error| redacted("cannot read D1 migration history", error))?;
        ensure!(
            MIGRATIONS.get(index).is_some_and(|(known, _)| *known == name),
            "unknown or out-of-order D1 migration at position {}",
            index + 1
        );
        version += 1;
    }
    ensure!(version > 0, "the D1 migration history is empty");
    Ok(version)
}

fn counts(conn: &Connection) -> rusqlite::Result<Vec<(String, u64)>> {
    let mut query = conn.prepare(
        "SELECT name FROM pragma_table_list WHERE schema = 'main' AND type IN ('table', 'shadow', 'virtual')
         AND name <> 'sqlite_schema' ORDER BY name",
    )?;
    query
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|name| {
            let name = name?;
            let sql = format!("SELECT count(*) FROM main.\"{}\"", name.replace('"', "\"\""));
            let count = conn.query_row(&sql, [], |row| row.get(0))?;
            Ok((name, count))
        })
        .collect()
}

fn check(conn: &Connection) -> anyhow::Result<()> {
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| redacted("integrity_check failed", error))?;
    ensure!(integrity == "ok", "integrity_check failed");
    let bad: u64 = conn
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| row.get(0))
        .map_err(|error| redacted("foreign_key_check failed", error))?;
    ensure!(bad == 0, "foreign_key_check found {bad} violations");
    Ok(())
}

fn check_schema(conn: &Connection, version: usize) -> anyhow::Result<()> {
    let expected = Connection::open_in_memory()?;
    for (_, sql) in &MIGRATIONS[..version] {
        expected.execute_batch(sql)?;
    }
    let expected = schema(&expected)?;
    let actual = schema(conn).map_err(|error| redacted("cannot read the exported schema", error))?;
    ensure!(expected.is_subset(&actual), "the export schema is incomplete for migration {version}");
    Ok(())
}

fn schema(conn: &Connection) -> rusqlite::Result<BTreeSet<(String, String)>> {
    let mut query = conn.prepare("SELECT type, name FROM sqlite_schema WHERE sql IS NOT NULL")?;
    query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
}

// SQLite can put the SQL statement or its values in an error.
fn redacted(context: &str, error: rusqlite::Error) -> anyhow::Error {
    match error.sqlite_error_code() {
        Some(code) => anyhow::anyhow!("{context} ({code:?})"),
        None => anyhow::anyhow!("{context}"),
    }
}
