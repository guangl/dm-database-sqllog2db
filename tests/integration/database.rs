use super::support::{cli, write_test_log};
use dm_database_sqllog2db::config::Config;
use duckdb::Connection;
use std::fs;

fn fixture(driver: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_test_log(&dir.path().join("input.log"), 5);
    fs::write(
        dir.path().join("db.toml"),
        format!("[sqllog]\ninputs=['input.log']\n[exporter.database]\nbatch_size=2\n{driver}\n"),
    )
    .unwrap();
    dir
}

fn run(dir: &tempfile::TempDir) -> assert_cmd::assert::Assert {
    cli()
        .current_dir(dir.path())
        .args(["run", "-c", "db.toml"])
        .assert()
}

#[test]
fn duckdb_appends_by_column_name_and_preserves_nulls() {
    let dir = fixture(
        "driver='duckdb'\nfile='logs.db'\n[output]\nfields=['sql','exec_id','exec_time_us']",
    );
    run(&dir).success();
    let path = dir.path().join("db.toml");
    let config = fs::read_to_string(&path).unwrap();
    fs::write(path, config.replace("'sql','exec_id'", "'exec_id','sql'")).unwrap();
    run(&dir).success();
    let db = Connection::open(dir.path().join("logs.db")).unwrap();
    let counts = db.query_row("SELECT count(*), count(exec_id), count(exec_time_us), count(*) FILTER (WHERE sql LIKE '%id=4%') FROM sqllog", [], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?))).unwrap();
    assert_eq!(counts, (10, 8, 0, 2));
}

#[test]
fn duckdb_constraint_error_rolls_back_prior_batches() {
    let dir = fixture("driver='duckdb'\nfile='logs.db'\n[output]\nfields=['exec_id']");
    let open = || Connection::open(dir.path().join("logs.db")).unwrap();
    open().execute_batch("CREATE TABLE sqllog(exec_id BIGINT CHECK (exec_id < 4)); INSERT INTO sqllog VALUES (-1)").unwrap();
    run(&dir).failure();
    let count: i64 = open()
        .query_row("SELECT count(*) FROM sqllog", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn database_config_rejects_unsafe_or_ambiguous_targets() {
    for driver in [
        "driver='duckdb'\nfile=':memory:'",
        "driver='duckdb'\nfile='test.db'\ntable='a;DROP TABLE t'",
        "driver='duckdb'\nfile='test.db'\nbatch_size=0",
        "driver='duckdb'\nfile='test.db'\n[exporter.csv]\nfile='out.csv'",
        "driver='dameng'\nhost='localhost'\nuser='u'\nport=0",
        "driver='dameng'\nhost='localhost'\nuser='u'\npassword='x'",
        "driver='duckdb'\nfile='test.db'\n[output]\nfields=['sql','sql']",
        "driver='unknown'",
    ] {
        let config = format!("[sqllog]\ninputs=['x']\n[exporter.database]\n{driver}");
        if let Ok(cfg) = toml::from_str::<Config>(&config) {
            assert!(cfg.validate().is_err(), "{driver}");
        }
    }
}

#[test]
fn database_file_override_skips_connection() {
    let dir = fixture(
        "driver='dameng'\nhost='localhost'\nuser='u'\npassword_env='UNSET_DATABASE_TEST_PASSWORD'",
    );
    run(&dir)
        .failure()
        .stderr(predicates::str::contains("UNSET_DATABASE_TEST_PASSWORD"));
    cli()
        .current_dir(dir.path())
        .args(["run", "-c", "db.toml", "-o", "out.csv"])
        .assert()
        .success();
    assert!(dir.path().join("out.csv").exists());
}

#[test]
#[ignore = "requires isolated DM8 and DM_HOST, DM_PORT, DM_USER, DM_PASS"]
fn dameng_live_import() {
    let host = std::env::var("DM_HOST").unwrap();
    let port = std::env::var("DM_PORT").unwrap().parse::<u16>().unwrap();
    let user = std::env::var("DM_USER").unwrap();
    let mut observer = dameng::Client::new(&host, port);
    observer
        .connect(&user, &std::env::var("DM_PASS").unwrap())
        .unwrap();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let table = format!("SQLLOG_{nonce}");
    let dir = fixture(&format!(
        "driver='dameng'\nhost={host:?}\nport={port}\nuser={user:?}\ntable='{table}'"
    ));
    let path = dir.path().join("input.log");
    let long_sql = format!("SELECT '{}' FROM dual", "中文".repeat(6000));
    let data = fs::read_to_string(&path)
        .unwrap()
        .replace("SELECT * FROM t WHERE id=1", &long_sql);
    fs::write(path, data).unwrap();
    let first = run(&dir);
    let second = run(&dir);
    let result = observer.query(&format!(
        "SELECT count(*), count(\"exec_id\"), count(\"exec_time_us\"), max(\"exec_id\"), \
         max(length(\"sql\")), sum(case when substr(\"sql\",9,2)='中文' then 1 else 0 end) FROM {table} WHERE \"username\"='TESTUSER'"
    ));
    observer
        .execute(&format!("DROP TABLE IF EXISTS {table}"))
        .unwrap();
    first.success();
    second.success();
    let result = result.unwrap();
    let row = result.first().unwrap();
    for (i, n) in [10, 8, 0, 4].into_iter().enumerate() {
        assert_eq!(row.get::<i64>(i).unwrap(), n);
    }
    assert_eq!(
        row.get::<i64>(4).unwrap(),
        i64::try_from(format!("{long_sql}. ").chars().count()).unwrap()
    );

    assert_eq!(row.get::<i64>(5).unwrap(), 2);
    let config = dir.path().join("db.toml");
    let mut data = fs::read_to_string(&config).unwrap();
    data.push_str("[output]\nfields=['exec_id']\n");
    fs::write(config, data).unwrap();
    observer
        .execute(&format!(
            "CREATE TABLE {table} (\"exec_id\" BIGINT CHECK (\"exec_id\" < 4))"
        ))
        .unwrap();
    let failed = run(&dir);
    let count = observer.query(&format!("SELECT count(*) FROM {table}"));
    observer.execute(&format!("DROP TABLE {table}")).unwrap();
    failed
        .failure()
        .stderr(predicates::str::contains("Dameng batch insert"));
    assert_eq!(count.unwrap().scalar::<i64>().unwrap(), 0);
}

#[test]
fn duckdb_uses_filtered_normalized_values_without_executing_sql() {
    let dir = fixture(
        "driver='duckdb'\nfile='out/logs.db'\n[replace_parameters]\ntags=['INS']\n[filter.include]\nusers=['U']\n[output]\nfields=['normalized_sql','sql']",
    );
    fs::write(dir.path().join("input.log"), "\
2025-01-15 10:30:28.010 (EP[0] sess:0x1 user:U trxid:1 stmt:0x2 appname:A ip:10.0.0.1) PARAMS(SEQNO, TYPE, DATA)={(0, VARCHAR, 'alice')}\n\
2025-01-15 10:30:28.011 (EP[0] sess:0x1 user:U trxid:1 stmt:0x2 appname:A ip:10.0.0.1) [INS] INSERT INTO t(name) VALUES (?). EXECTIME: 2(ms) ROWCOUNT: 1(rows) EXEC_ID: 101.\n\
2025-01-15 10:30:28.012 (EP[0] sess:0x1 user:V trxid:2 stmt:0x2 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 102.\n").unwrap();
    run(&dir).success();
    let db = Connection::open(dir.path().join("out/logs.db")).unwrap();
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM sqllog WHERE normalized_sql LIKE ? AND sql LIKE '%(?)%'",
            ["%VALUES ('alice')%"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    let skipped: i64 = db
        .query_row(
            "SELECT count(*) FROM sqllog WHERE sql LIKE '%SELECT 1%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(skipped, 0);
}

#[test]
fn database_output_cannot_alias_an_input_or_error_log() {
    for driver in [
        "driver='duckdb'\nfile='input.log'",
        "driver='duckdb'\nfile='logs.db'\n[error]\nfile='logs.db'",
        "driver='dameng'\nhost='localhost'\nuser='u'\n[error]\nfile='input.log'",
    ] {
        let dir = fixture(driver);
        let input = dir.path().join("input.log");
        let original = fs::read(&input).unwrap();
        run(&dir)
            .failure()
            .stderr(predicates::str::contains("file"));
        assert_eq!(fs::read(input).unwrap(), original);
    }
}

#[test]
fn duckdb_cli_uses_default_table_or_existing_duckdb_options() {
    let dir = fixture("driver='duckdb'\nfile='unused.db'\ntable='custom'");
    for args in [
        vec!["run", "input.log", "-o", "logs.duckdb"],
        vec!["run", "-c", "db.toml", "-o", "logs.duckdb"],
    ] {
        cli().current_dir(dir.path()).args(args).assert().success();
    }
    assert!(!dir.path().join("unused.db").exists());
    let db = Connection::open(dir.path().join("logs.duckdb")).unwrap();
    for table in ["custom", "sqllog"] {
        let count: i64 = db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 5);
    }
}
