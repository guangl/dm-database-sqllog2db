use super::support::cli;
use dm_database_sqllog2db::cli::init::{ExporterChoice, handle_init, run_wizard};
use dm_database_sqllog2db::config::Config;
use predicates::str::contains;

fn default_template() -> String {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    handle_init(path.to_str().unwrap(), false).unwrap();
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn test_handle_init_creates_config_file() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    handle_init(config_path.to_str().unwrap(), false).unwrap();
    assert!(config_path.exists());
    let content = std::fs::read_to_string(&config_path).unwrap();
    assert!(
        content.contains("[sqllog]"),
        "init template should contain [sqllog] section"
    );
    assert!(content.contains("[exporter.parquet]"));
    assert!(!content.contains("\n[exporter.csv]"));
}

#[test]
fn test_handle_init_fails_if_exists_without_force() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    std::fs::write(&config_path, "existing").unwrap();
    let result = handle_init(config_path.to_str().unwrap(), false);
    assert!(result.is_err());
}

#[test]
fn test_handle_init_force_overwrites_existing() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    std::fs::write(&config_path, "old content").unwrap();
    handle_init(config_path.to_str().unwrap(), true).unwrap();
    let content = std::fs::read_to_string(&config_path).unwrap();
    assert!(content.contains("[sqllog]"));
}

#[test]
fn test_handle_init_zh_template() {
    let content = default_template();
    assert!(
        content.contains("[sqllog]"),
        "init template should contain [sqllog] section"
    );
    assert!(
        content.contains("SQL 日志路径列表"),
        "init template should contain 'SQL 日志路径列表' comment"
    );
    assert!(
        content.contains("日志级别"),
        "init template should contain '日志级别' comment"
    );
}

#[test]
fn test_init_template_has_csv_append_comment() {
    let content = default_template();
    assert!(
        content.contains("追加到已有 CSV 文件而非覆盖"),
        "init template should contain csv append comment"
    );
    assert!(
        content.contains("CSV 输出文件路径"),
        "init template should contain csv file comment"
    );
}

#[test]
fn test_init_template_has_filter_inline_comments() {
    let content = default_template();
    let cfg: Config = toml::from_str(&content).unwrap();
    assert!(cfg.filter.is_none());
    assert!(cfg.logging.is_none());
    assert!(cfg.replace_parameters.is_none());
    assert!(content.contains("[filter.include]"));
    assert!(content.contains("[filter.exclude]"));
    assert!(!content.contains("[filter.indicators]"));
    assert!(!content.contains("[filter.sql]"));
}

#[test]
fn test_init_generates_new_nested_format() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.toml");
    let path_str = path.to_str().unwrap();
    handle_init(path_str, false).unwrap();
    let content = std::fs::read_to_string(&path).unwrap();
    assert!(
        content.contains("[filter.include]"),
        "init template must contain [filter.include]"
    );
    assert!(
        content.contains("[filter.exclude]"),
        "init template must contain [filter.exclude]"
    );
    assert!(
        !content.contains("[filter.indicators]"),
        "transaction metrics belong in include/exclude"
    );
    assert!(
        !content.contains("[filter.sql]"),
        "SQL belongs in include/exclude"
    );
    assert!(
        content.contains("[replace_parameters]"),
        "init template must contain [replace_parameters]"
    );
    assert!(
        !content.contains("[pipeline."),
        "init template must NOT contain legacy [pipeline.*]"
    );
    assert!(
        !content.contains("\nusernames = "),
        "init template must not contain active 'usernames' field"
    );
    assert!(
        !content.contains("\ninclude_patterns = "),
        "init template must not contain active 'include_patterns' field"
    );
    let cfg: Config = toml::from_str(&content).unwrap();
    cfg.validate().unwrap();
}

#[test]
fn test_init_generated_en_template_passes_validate() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    handle_init(path.to_str().unwrap(), true).unwrap();
    let cfg = Config::from_file(&path).unwrap();
    assert!(
        cfg.validate().is_ok(),
        "EN init template must pass validate()"
    );
    let content = std::fs::read_to_string(&path).unwrap();
    assert!(
        !content.contains("pipeline."),
        "EN init template must not contain any 'pipeline.' substring"
    );
}

/// Phase 53 init 模板：生成文件包含 [stats] 注释段与三字段示例。
#[test]
fn test_init_template_contains_stats_section() {
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("cfg.toml");

    cli()
        .args(["init", "-o"])
        .arg(&out_file)
        .args(["--force"])
        .assert()
        .success();

    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains("[stats]"),
        "template should contain [stats]"
    );
    assert!(
        content.contains("# from = \"2024"),
        "template should contain commented from field"
    );
    assert!(
        content.contains("# to"),
        "template should contain commented to field"
    );
    assert!(
        content.contains("# top"),
        "template should contain commented top field"
    );
    assert!(
        content.contains("YYYY-MM-DD HH:MM:SS"),
        "template should contain format hint YYYY-MM-DD HH:MM:SS"
    );
}

/// TEST-02 (Phase 57): init 子命令 CLI 在新路径下成功创建配置文件并退出 0。
#[test]
fn test_cli_init_creates_file_exit_0() {
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("new_config.toml");

    cli().args(["init", "-o"]).arg(&out_file).assert().success();

    assert!(out_file.exists(), "init must create the config file");
    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains("[sqllog]"),
        "generated config must contain [sqllog] section"
    );
}

/// TEST-02 (Phase 57): init 子命令 CLI 在目标文件已存在且未传 --force 时退出非零，stderr 包含 "already exists"。
#[test]
fn test_cli_init_existing_file_without_force_exits_nonzero() {
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("existing.toml");
    std::fs::write(&out_file, "existing content").unwrap();

    cli()
        .args(["init", "-o"])
        .arg(&out_file)
        .assert()
        .failure()
        .stderr(contains("already exists"));
}

/// COMPAT-03: `sqllog2db init` 生成的 config.toml 模板不包含已删除的并行相关字段
/// （如 "parallel" 或 "jobs" 字样）。
#[test]
fn test_init_no_legacy_parallel_fields() {
    let content = default_template();
    assert!(
        !content.contains("parallel"),
        "init template must not contain 'parallel' field, got:\n{content}"
    );
    assert!(
        !content.contains("jobs"),
        "init template must not contain 'jobs' field, got:\n{content}"
    );
    // 验证核心格式字段仍然存在（格式未被破坏）
    assert!(
        content.contains("[sqllog]"),
        "init template must still contain [sqllog] section"
    );
    assert!(
        content.contains("[exporter.csv]"),
        "init template must still contain [exporter.csv] section"
    );
}

#[test]
fn test_wizard_integration_all_defaults() {
    let input = b"\n\n\n";
    let mut reader = std::io::Cursor::new(input.as_ref());
    let mut writer = Vec::<u8>::new();
    let answers = run_wizard(&mut reader, &mut writer).unwrap();
    assert_eq!(answers.inputs, "sqllogs");
    assert!(matches!(answers.exporter, ExporterChoice::Parquet));
    assert_eq!(
        answers.parquet_file.as_deref(),
        Some("outputs/sqllog.parquet")
    );
}

/// INIT-01/02: `init -i` 全默认 Enter×3，退出 0，生成含默认路径的 config.toml
#[test]
fn test_cli_init_interactive_all_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("cfg.toml");

    cli()
        .args(["init", "-i", "-o"])
        .arg(&out_file)
        .write_stdin("\n\n\n")
        .assert()
        .success();

    assert!(out_file.exists(), "init -i must create the config file");
    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains(r#"inputs = ["sqllogs"]"#),
        "default inputs must be sqllogs"
    );
    assert!(
        content.contains(r#"file = "outputs/sqllog.parquet""#),
        "default parquet file path must be outputs/sqllog.parquet"
    );
}

/// INIT-02: `init -i` 自定义 inputs 路径，生成的 config.toml 包含自定义值
#[test]
fn test_cli_init_interactive_custom_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("cfg.toml");

    cli()
        .args(["init", "-i", "-o"])
        .arg(&out_file)
        .write_stdin("my/dir\n\n\n")
        .assert()
        .success();

    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains(r#"inputs = ["my/dir"]"#),
        "custom inputs path must appear in generated config"
    );
}

/// SC4: 向导生成的 config.toml 能被 `validate` 子命令通过
#[test]
fn test_cli_init_interactive_generates_validatable_config() {
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("cfg.toml");

    cli()
        .args(["init", "-i", "-o"])
        .arg(&out_file)
        .write_stdin("\n\n\n")
        .assert()
        .success();

    cli()
        .args(["validate", "-c"])
        .arg(&out_file)
        .assert()
        .success();
}

/// INIT-03: 交互式全默认与非交互式生成的 config.toml 字节级相同
#[test]
fn test_cli_init_interactive_format_matches_non_interactive() {
    let dir = tempfile::tempdir().unwrap();
    let interactive_file = dir.path().join("a.toml");
    let non_interactive_file = dir.path().join("b.toml");

    // 交互式（全默认）
    cli()
        .args(["init", "-i", "-o"])
        .arg(&interactive_file)
        .write_stdin("\n\n\n")
        .assert()
        .success();

    // 非交互式
    cli()
        .args(["init", "-o"])
        .arg(&non_interactive_file)
        .assert()
        .success();

    let interactive_content = std::fs::read_to_string(&interactive_file).unwrap();
    let non_interactive_content = std::fs::read_to_string(&non_interactive_file).unwrap();
    assert_eq!(
        interactive_content, non_interactive_content,
        "interactive and non-interactive must produce identical default config"
    );
}

/// D-02: interactive 模式下文件已存在且未传 --force 时退出非零，stderr 含 "already exists"
#[test]
fn test_cli_init_interactive_existing_without_force_fails() {
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("cfg.toml");
    std::fs::write(&out_file, "existing content").unwrap();

    cli()
        .args(["init", "-i", "-o"])
        .arg(&out_file)
        .write_stdin("")
        .assert()
        .failure()
        .stderr(contains("already exists"));
}

/// IN-03: `init -i --force` overwrites an existing file with the wizard output
#[test]
fn test_cli_init_interactive_force_overwrites_existing() {
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("cfg.toml");
    std::fs::write(&out_file, "old content").unwrap();

    cli()
        .args(["init", "-i", "-o"])
        .arg(&out_file)
        .arg("--force")
        .write_stdin("\n\n\n")
        .assert()
        .success();

    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains("[sqllog]"),
        "force should overwrite with template config"
    );
    assert!(
        !content.contains("old content"),
        "old content must be replaced"
    );
}
