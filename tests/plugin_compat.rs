//! Compatibility checks for the `dameng-cli` plugin contract.

use std::process::Command;

fn stderr_of(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn single_file_plugin_reports_metadata_without_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .arg("--dameng-plugin-info")
        .current_dir(dir.path())
        .env("SQLLOG2DB_CONFIG", dir.path().join("missing.toml"))
        .env("RUST_LOG", "trace")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr_of(&output));
    assert_eq!(output.stderr, Vec::<u8>::new());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    let info: toml::Value = toml::from_str(std::str::from_utf8(&output.stdout).unwrap()).unwrap();
    assert_eq!(info["api_version"].as_integer(), Some(1));
    assert_eq!(info["id"].as_str(), Some("@guangl/sqllog2db"));
    assert_ne!(info["name"].as_str().unwrap(), "");
    assert_eq!(
        info["description"].as_str(),
        Some(env!("CARGO_PKG_DESCRIPTION"))
    );
    assert_eq!(info["version"].as_str(), Some(env!("CARGO_PKG_VERSION")));
    for shell in ["bash", "zsh"] {
        assert!(
            info["completions"][shell]
                .as_str()
                .unwrap()
                .contains("__complete")
        );
    }
}

#[test]
fn init_honors_environment_and_explicit_output_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let default = dir.path().join("config.toml");
    std::fs::write(&default, "working directory config must survive").unwrap();
    let custom = dir.path().join("custom.toml");
    let output = Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .current_dir(dir.path())
        .env("SQLLOG2DB_CONFIG", &custom)
        .args(["init", "--force"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr_of(&output));
    assert!(
        std::fs::read_to_string(&custom)
            .unwrap()
            .contains("[exporter.parquet]")
    );
    assert_eq!(
        std::fs::read_to_string(&default).unwrap(),
        "working directory config must survive"
    );

    let explicit = dir.path().join("explicit.toml");
    std::fs::write(&custom, "environment file must survive").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .current_dir(dir.path())
        .env("SQLLOG2DB_CONFIG", &custom)
        .args(["init", "-o"])
        .arg(&explicit)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr_of(&output));
    assert!(explicit.is_file());
    assert_eq!(
        std::fs::read_to_string(&custom).unwrap(),
        "environment file must survive"
    );
}

#[test]
fn plugin_completion_is_read_only_and_context_aware() {
    let dir = tempfile::tempdir().unwrap();
    let query = |words: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
            .env("SQLLOG2DB_CONFIG", "missing.toml")
            .env("RUST_LOG", "trace")
            .env("HOME", dir.path())
            .env("USERPROFILE", dir.path())
            .current_dir(dir.path())
            .arg("__complete")
            .args(words)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stderr_of(&output));
        assert_eq!(output.stderr, Vec::<u8>::new());
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert!(query(&[""]).contains(&"run".to_owned()));
    assert_eq!(query(&["st"]), ["stats"]);
    assert!(query(&["run", "--"]).contains(&"--input".to_owned()));
    assert!(!query(&["--quiet", "run", "--"]).contains(&"--verbose".to_owned()));
    assert!(query(&["run", "-i", "one.log", "--"]).contains(&"--input".to_owned()));
    assert_eq!(query(&["stats", "--top", ""]), Vec::<String>::new());
    assert_eq!(query(&["stats", "--from=20"]), Vec::<String>::new());
    assert_eq!(query(&["run", "--", ""]), Vec::<String>::new());
    assert_eq!(query(&["--", ""]), Vec::<String>::new());
    assert_eq!(query(&["--", "run", ""]), Vec::<String>::new());
    std::fs::write(dir.path().join("sample config.toml"), "invalid").unwrap();
    std::fs::create_dir(dir.path().join("samples")).unwrap();
    for words in [["stats", "first.log", "sam"], ["run", "--", "sam"]] {
        assert_eq!(query(&words), ["sample config.toml", "samples/"]);
    }
    assert_eq!(
        query(&["run", "-c", "sam"]),
        ["sample config.toml", "samples/"]
    );
    assert_eq!(
        query(&["init", "--output=sam"]),
        ["--output=sample config.toml", "--output=samples/"]
    );
    assert_eq!(
        query(&["run", "-c=sam"]),
        ["-c=sample config.toml", "-c=samples/"]
    );
    assert_eq!(
        query(&["run", "-isam"]),
        ["-isample config.toml", "-isamples/"]
    );
    assert_eq!(
        query(&["init", "-o=sam"]),
        ["-o=sample config.toml", "-o=samples/"]
    );
    assert_eq!(
        query(&["run", "-csample config.toml", "st"]),
        Vec::<String>::new()
    );
    assert!(query(&["run", "-csample config.toml", "--"]).contains(&"--input".to_owned()));
    assert_eq!(
        query(&["run", "-c", "~/sam"]),
        ["~/sample config.toml", "~/samples/"]
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path().join("samples"), dir.path().join("linked")).unwrap();
        std::fs::write(dir.path().join("samples/nested.toml"), "invalid").unwrap();
        assert_eq!(query(&["run", "-c", "link"]), ["linked/"]);
        assert_eq!(query(&["run", "-c", "linked/ne"]), ["linked/nested.toml"]);
    }
    assert!(!dir.path().join("config.toml").exists());
}

#[test]
fn completion_handles_limits_enums_and_missing_home() {
    let dir = tempfile::tempdir().unwrap();
    let query = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
            .current_dir(dir.path())
            .env_remove("HOME")
            .env_remove("USERPROFILE")
            .arg("__complete")
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(query(&["stats", "--rank-by", "p"]), "p95\n");
    assert_eq!(query(&["run", "-c", "~/"]), "");
    assert_eq!(query(&["run", "-i", "absent/"]), "");
    std::fs::write(dir.path().join(".hidden"), "").unwrap();
    for i in 0..340 {
        std::fs::write(dir.path().join(format!("{i:0200}")), "").unwrap();
    }
    let result = query(&["run", "-i", ""]);
    assert!(!result.contains(".hidden"));
    assert_eq!(result.lines().count(), 65536 / 201);
}
