use std::{fs, path::Path, process::Command};

use cfbrello::platform::Database;
use rusqlite::Connection;

const INITIAL: &str = include_str!("../migrations/001_init.sql");
const HISTORY: &str = "CREATE TABLE d1_migrations (id INTEGER PRIMARY KEY, name TEXT UNIQUE);
    INSERT INTO d1_migrations VALUES (1, '001_init.sql');";

fn binary() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cfbrello"));
    command.env_remove("CFBRELLO_PUBLIC_URL");
    command
}

fn count(conn: &Connection, sql: &str) -> u64 {
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn import_sqlite_includes_wal_and_starts_at_the_next_migration() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("export.sqlite");
    let source = Connection::open(&input).unwrap();
    source.execute_batch("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;").unwrap();
    source.execute_batch(INITIAL).unwrap();
    source.execute_batch(HISTORY).unwrap();
    source.execute("INSERT INTO card (id, list_id, title, position) VALUES (10, 1, 'A kiwi', 0)", []).unwrap();

    let target = dir.path().join("cfbrello.db");
    let result = binary().arg("import-d1").args([&input, &target]).output().unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let report = String::from_utf8(result.stdout).unwrap();
    assert!(report.contains("migration 1.") && report.contains("Row counts match") && !report.contains("A kiwi"));
    let copy = Connection::open(&target).unwrap();
    assert_eq!(count(&copy, "PRAGMA user_version"), 1);
    assert_eq!(count(&copy, "SELECT count(*) FROM card_fts WHERE card_fts MATCH 'kiwi'"), 1);

    let before = fs::read(&target).unwrap();
    assert!(!binary().arg("import-d1").args([&input, &target]).output().unwrap().status.success());
    assert_eq!(fs::read(&target).unwrap(), before);
    assert!(count(&source, "PRAGMA user_version") == 0);
    drop(copy);

    drop(Database::open(&target).unwrap());
    let copy = Connection::open(&target).unwrap();
    assert!(count(&copy, "PRAGMA user_version") > 1);
    assert_eq!(count(&copy, "SELECT count(*) FROM card WHERE id = 10"), 1);
    assert_eq!(count(&copy, "SELECT count(*) FROM user"), 1);
}

#[test]
fn import_full_sql_loads_the_fts_schema_and_preserves_triggers() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("export.sql");
    let target = dir.path().join("cfbrello.db");
    fs::write(
        &input,
        format!(
            r"PRAGMA foreign_keys=OFF;
        BEGIN TRANSACTION;
        {INITIAL}
        {HISTORY}
        INSERT INTO card (id, list_id, title, position) VALUES (10, 1, unistr('A kiwi\000adata'), 0);
        PRAGMA writable_schema=ON;
        DELETE FROM sqlite_schema WHERE name = 'card_fts';
        INSERT INTO sqlite_schema VALUES ('table','card_fts','card_fts',0,
          'CREATE VIRTUAL TABLE card_fts USING fts5 (title, description, comments, tokenize = ''unicode61'')');
        PRAGMA writable_schema=OFF;
        COMMIT;"
        ),
    )
    .unwrap();
    let result = binary().arg("import-d1").args([&input, &target]).output().unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let copy = Connection::open(&target).unwrap();
    assert_eq!(count(&copy, "SELECT count(*) FROM card_fts WHERE card_fts MATCH 'kiwi'"), 1);
    copy.execute("UPDATE card SET title = 'An orange' WHERE id = 10", []).unwrap();
    assert_eq!(count(&copy, "SELECT count(*) FROM card_fts WHERE card_fts MATCH 'orange'"), 1);
}

#[test]
fn invalid_imports_leave_no_target_and_hide_row_contents() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("export.sql");
    let target = dir.path().join("cfbrello.db");
    for (sql, error) in [
        ("BEGIN; SELECT 1;", "ends inside a transaction"),
        ("DROP TRIGGER card_fts_insert;", "schema is incomplete"),
        ("INSERT INTO d1_migrations VALUES (2, '009_sort.sql');", "out-of-order"),
        ("INSERT INTO card (list_id, title, position) VALUES (999, 'a private value', 0);", "foreign_key_check"),
        ("SELECT FROM 'a private value';", "cannot load D1 SQL"),
    ] {
        fs::write(&input, format!("{INITIAL}\n{HISTORY}\n{sql}")).unwrap();
        let result = binary().arg("import-d1").args([&input, &target]).output().unwrap();
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(!result.status.success() && !target.exists());
        assert!(stderr.contains(error) && !stderr.contains("a private value"), "{stderr}");
    }
}

fn blob_database(dir: &Path) {
    Connection::open(dir.join("cfbrello.db"))
        .unwrap()
        .execute_batch(
            "CREATE TABLE attachment (blob_key TEXT, size INTEGER);
         CREATE TABLE image (blob_key TEXT, size INTEGER);
         INSERT INTO attachment VALUES ('file', 4), ('file', 4);
         INSERT INTO image VALUES ('image', 5);",
        )
        .unwrap();
}

#[test]
fn checks_files_and_reports_each_difference() {
    let dir = tempfile::tempdir().unwrap();
    blob_database(dir.path());
    let blobs = dir.path().join("blobs");
    fs::create_dir(&blobs).unwrap();
    fs::write(blobs.join("file"), b"file").unwrap();
    fs::write(blobs.join("image"), b"image").unwrap();
    let check = || binary().arg("check-blobs").arg("--data-dir").arg(dir.path()).output().unwrap();
    let result = check();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    fs::write(blobs.join("file"), b"shorter?").unwrap();
    fs::write(blobs.join("extra"), b"extra").unwrap();
    fs::remove_file(blobs.join("image")).unwrap();
    let result = check();
    assert!(!result.status.success());
    let report = String::from_utf8(result.stdout).unwrap();
    for line in ["Missing \"image\"", "Extra \"extra\"", "Wrong size \"file\"", "1 missing, 1 extra, 1 wrong size"] {
        assert!(report.contains(line), "{report}");
    }
}

#[tokio::test]
async fn checks_s3_with_path_style_and_pagination() {
    use axum::{Router, extract::Query, routing::get};
    use std::collections::HashMap;
    use tokio::net::TcpListener;

    let dir = tempfile::tempdir().unwrap();
    blob_database(dir.path());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let store = Router::new().route(
        "/example",
        get(|Query(query): Query<HashMap<String, String>>| async move {
            assert_eq!(query.get("list-type").map(String::as_str), Some("2"));
            let (key, size, last) = match query.get("continuation-token").map(String::as_str) {
                None => {
                    ("file", 4, "<IsTruncated>true</IsTruncated><NextContinuationToken>next</NextContinuationToken>")
                }
                Some("next") => ("image", 5, "<IsTruncated>false</IsTruncated>"),
                _ => panic!("unexpected continuation token"),
            };
            format!(
                "<ListBucketResult>{last}<Contents><Key>{key}</Key><Size>{size}</Size><ETag>test</ETag>
            <LastModified>2027-01-01T00:00:00Z</LastModified></Contents></ListBucketResult>"
            )
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, store).await.unwrap() });
    let result = tokio::process::Command::from(binary())
        .arg("check-blobs")
        .arg("--data-dir")
        .arg(dir.path())
        .args([
            "--s3-bucket",
            "example",
            "--s3-endpoint",
            &endpoint,
            "--s3-access-key-id",
            "key",
            "--s3-secret-access-key",
            "secret",
        ])
        .output()
        .await
        .unwrap();
    server.abort();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
}
