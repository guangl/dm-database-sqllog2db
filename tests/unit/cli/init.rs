use super::*;
use crate::error::ConfigError;

#[test]
fn test_wizard_all_defaults() {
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
    assert!(answers.csv_file.is_none());
    assert!(answers.render().contains("outputs/sqllog.parquet"));
}

#[test]
fn test_wizard_custom_csv_path() {
    let input = b"my/logs\ncsv\nmy_out/result.csv\n";
    let mut reader = std::io::Cursor::new(input.as_ref());
    let mut writer = Vec::<u8>::new();
    let answers = run_wizard(&mut reader, &mut writer).unwrap();
    assert_eq!(answers.inputs, "my/logs");
    assert!(matches!(answers.exporter, ExporterChoice::Csv));
    assert_eq!(answers.csv_file.as_deref(), Some("my_out/result.csv"));
}

#[test]
fn test_wizard_invalid_format_three_times_returns_err() {
    let input = b"\nbad\nbad\nbad\n";
    let mut reader = std::io::Cursor::new(input.as_ref());
    let mut writer = Vec::<u8>::new();
    let result = run_wizard(&mut reader, &mut writer);
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(
        matches!(&err, Error::Config(ConfigError::InvalidValue { field, .. }) if field == "exporter"),
        "expected ConfigError::InvalidValue with field='exporter', got: {err:?}"
    );
}

#[test]
fn test_wizard_writer_receives_prompts() {
    let input = b"\n\n\n";
    let mut reader = std::io::Cursor::new(input.as_ref());
    let mut writer = Vec::<u8>::new();
    run_wizard(&mut reader, &mut writer).unwrap();
    let output = String::from_utf8(writer).unwrap();
    assert!(
        output.contains("SQL log 输入目录"),
        "prompt should contain 'SQL log 输入目录'"
    );
    assert!(
        output.contains("导出格式 (parquet/csv/duckdb/dameng)"),
        "prompt should contain all exporter choices"
    );
    assert!(
        output.contains("Parquet 输出文件路径"),
        "default wizard should prompt for a Parquet path"
    );
}

#[test]
fn test_apply_csv_default() {
    let answers = WizardAnswers {
        inputs: "sqllogs".to_owned(),
        exporter: ExporterChoice::Csv,
        parquet_file: None,
        csv_file: Some("outputs/sqllog.csv".to_owned()),
    };
    let output = answers.render();
    assert_eq!(
        output,
        template::csv(DEFAULT_INPUT, CsvExporterConfig::DEFAULT_FILE),
        "default CSV path should produce identical output to template"
    );
}

#[test]
fn test_apply_csv_custom() {
    let answers = WizardAnswers {
        inputs: "my/dir".to_owned(),
        exporter: ExporterChoice::Csv,
        parquet_file: None,
        csv_file: Some("out/r.csv".to_owned()),
    };
    let output = answers.render();
    assert!(
        output.contains(r#"inputs = ["my/dir"]"#),
        "custom inputs should appear in output"
    );
    assert!(
        output.contains(r#"file = "out/r.csv""#),
        "custom csv path should appear in output"
    );
    assert!(
        output.contains("[exporter.csv]"),
        "[exporter.csv] section should be active (not commented)"
    );
    assert!(
        !output.contains("sqlite"),
        "template should only contain file exporters"
    );
}

#[test]
fn test_apply_does_not_corrupt_logging_file() {
    let answers_csv = WizardAnswers {
        inputs: "sqllogs".to_owned(),
        exporter: ExporterChoice::Csv,
        parquet_file: None,
        csv_file: Some("outputs/sqllog.csv".to_owned()),
    };
    let output_csv = answers_csv.render();
    assert!(
        output_csv.contains(r#"file = "logs/sqllog2db.log""#),
        "logging.file must not be corrupted in CSV mode"
    );
}

#[test]
fn test_apply_output_parses_as_config_csv() {
    let answers = WizardAnswers {
        inputs: "sqllogs".to_owned(),
        exporter: ExporterChoice::Csv,
        parquet_file: None,
        csv_file: Some("outputs/sqllog.csv".to_owned()),
    };
    let content = answers.render();
    let cfg: crate::config::Config =
        toml::from_str(&content).expect("CSV output should parse as valid TOML Config");
    cfg.validate()
        .expect("CSV output should pass Config::validate()");
}

#[test]
fn wizard_rejects_removed_exporter() {
    let mut reader = std::io::Cursor::new(b"\nsqlite\nsqlite\nsqlite\n");
    let mut writer = Vec::new();
    let error = run_wizard(&mut reader, &mut writer).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("must be 'parquet', 'csv', 'duckdb' or 'dameng'")
    );
    assert!(
        !template::parquet(DEFAULT_INPUT, ParquetExporterConfig::DEFAULT_FILE).contains("sqlite")
    );
    assert!(!template::csv(DEFAULT_INPUT, CsvExporterConfig::DEFAULT_FILE).contains("sqlite"));
}

#[test]
fn wizard_renders_each_path_only_in_its_own_setting() {
    for format in ["csv", "parquet"] {
        let answers = format!("C:\\中文\\\"quoted\"\n{format}\nD:\\导出\\result.{format}\n");
        let wizard = run_wizard(&mut answers.as_bytes(), &mut Vec::new()).unwrap();
        let config: crate::config::Config = toml::from_str(&wizard.render()).unwrap();
        config.validate().unwrap();
        assert_eq!(config.sqllog.inputs, ["C:/中文/\"quoted\""]);
        assert_eq!(
            config.exporter.output_file().unwrap(),
            format!("D:/导出/result.{format}")
        );
    }
}

#[test]
fn wizard_database_options_round_trip_without_passwords() {
    use crate::config::database::DatabaseDriver;
    for input in [
        "\nduckdb\nlogs.duckdb\n",
        "\ndameng\nlocalhost\n5238\nwriter\n",
    ] {
        let answers = run_wizard(&mut input.as_bytes(), &mut Vec::new()).unwrap();
        let cfg: crate::config::Config = toml::from_str(&answers.render()).unwrap();
        cfg.validate().unwrap();
        match cfg.exporter.database.unwrap().driver {
            DatabaseDriver::DuckDb { file } => assert_eq!(file, "logs.duckdb"),
            DatabaseDriver::Dameng {
                host,
                port,
                user,
                password_env,
            } => {
                assert_eq!(
                    (host.as_str(), port, user.as_str(), password_env.as_str()),
                    ("localhost", 5238, "writer", "DM_PASS")
                );
            }
        }
    }
    assert!(run_wizard(&mut "\ndameng\n\n0\n".as_bytes(), &mut Vec::new()).is_err());
}
