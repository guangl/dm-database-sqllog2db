use super::*;

fn resolve_inputs(inputs: Vec<String>) -> Result<Vec<PathBuf>> {
    let cfg = Config {
        sqllog: crate::config::SqllogConfig {
            inputs,
            path_deprecated: None,
        },
        ..Config::default()
    };
    configured_files(&cfg)
}

#[test]
fn test_log_files_nonexistent_path() {
    let result = resolve_inputs(vec!["/this/does/not/exist/at/all".to_string()]);
    assert!(result.is_err());
}

#[test]
fn test_log_files_empty_directory() {
    let dir = tempfile::TempDir::new().unwrap();
    let files = resolve_inputs(vec![dir.path().to_string_lossy().into_owned()]).unwrap();
    assert_eq!(files, Vec::<std::path::PathBuf>::new());
}

#[test]
fn test_log_files_with_log_file() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("test.log"), "").unwrap();
    let files = resolve_inputs(vec![dir.path().to_string_lossy().into_owned()]).unwrap();
    assert_eq!(files.len(), 1);
}

#[test]
fn test_log_files_ignores_non_log_files() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("test.log"), "").unwrap();
    std::fs::write(dir.path().join("test.txt"), "").unwrap();
    std::fs::write(dir.path().join("test.csv"), "").unwrap();
    let files = resolve_inputs(vec![dir.path().to_string_lossy().into_owned()]).unwrap();
    assert_eq!(files.len(), 1);
}

#[test]
fn test_log_files_single_file() {
    let dir = tempfile::TempDir::new().unwrap();
    let file_path = dir.path().join("single.log");
    std::fs::write(&file_path, "").unwrap();
    let files = resolve_inputs(vec![file_path.to_string_lossy().into_owned()]).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0], file_path);
}

#[test]
fn test_log_files_sorted() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("c.log"), "").unwrap();
    std::fs::write(dir.path().join("a.log"), "").unwrap();
    std::fs::write(dir.path().join("b.log"), "").unwrap();
    let files = resolve_inputs(vec![dir.path().to_string_lossy().into_owned()]).unwrap();
    assert_eq!(files.len(), 3);
    let names: Vec<_> = files
        .iter()
        .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["a.log", "b.log", "c.log"]);
}

#[test]
fn test_log_files_glob_pattern() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("2025-01.log"), "").unwrap();
    std::fs::write(dir.path().join("2025-02.log"), "").unwrap();
    std::fs::write(dir.path().join("other.txt"), "").unwrap();
    let pattern = format!("{}/*.log", dir.path().display());
    let files = resolve_inputs(vec![pattern]).unwrap();
    assert_eq!(files.len(), 2);
}

#[test]
fn test_log_files_glob_no_match() {
    let dir = tempfile::TempDir::new().unwrap();
    let pattern = format!("{}/nomatch*.log", dir.path().display());
    let files = resolve_inputs(vec![pattern]).unwrap();
    assert_eq!(files, Vec::<std::path::PathBuf>::new());
}

#[test]
fn test_log_files_invalid_glob_pattern() {
    // '[' without closing ']' is an invalid glob pattern
    let result = resolve_inputs(vec!["/tmp/[invalid".to_string()]);
    assert!(result.is_err());
}

#[test]
fn test_log_files_multi_input_merge_and_dedup() {
    let base = tempfile::TempDir::new().unwrap();
    let dir_a = base.path().join("a");
    let dir_b = base.path().join("b");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    std::fs::write(dir_a.join("x.log"), "").unwrap();
    std::fs::write(dir_b.join("y.log"), "").unwrap();

    let input_a = dir_a.to_string_lossy().into_owned();
    let input_b = dir_b.to_string_lossy().into_owned();
    // 重复 dir_a：dedup 应过滤掉
    let files = resolve_inputs(vec![input_a.clone(), input_b, input_a]).unwrap();
    assert_eq!(
        files.len(),
        2,
        "dedup should produce 2 files, got: {files:?}"
    );
    // 验证字典序排序
    assert!(files[0] < files[1]);
}

#[test]
fn test_log_files_multi_input_mixes_file_dir_glob() {
    let base = tempfile::TempDir::new().unwrap();
    let dir1 = base.path().join("dir1");
    let dir2 = base.path().join("dir2");
    std::fs::create_dir_all(&dir1).unwrap();
    std::fs::create_dir_all(&dir2).unwrap();

    let single_log = base.path().join("single.log");
    std::fs::write(&single_log, "").unwrap();
    std::fs::write(dir1.join("a.log"), "").unwrap();
    std::fs::write(dir2.join("c.log"), "").unwrap();

    let glob_pattern = format!("{}/*.log", dir2.display());
    let files = resolve_inputs(vec![
        single_log.to_string_lossy().into_owned(),
        dir1.to_string_lossy().into_owned(),
        glob_pattern,
    ])
    .unwrap();
    assert_eq!(files.len(), 3, "expected 3 files, got: {files:?}");
}

#[test]
fn directory_and_special_input_errors_keep_path_context() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("vanished");
    let err = super::scan_directory(&missing).unwrap_err();
    assert!(err.to_string().contains("vanished"));
    let file = dir.path().join("plain");
    std::fs::write(&file, "").unwrap();
    let err = super::expand_single(file.join("child").to_str().unwrap()).unwrap_err();
    assert!(err.to_string().contains("child"));
    #[cfg(unix)]
    assert!(super::expand_single("/dev/null").is_err());
}

#[test]
fn literal_brackets_take_priority_over_glob_syntax() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sql[1].log");
    std::fs::write(&file, "").unwrap();
    std::fs::write(dir.path().join("sql1.log"), "").unwrap();
    assert_eq!(
        resolve_inputs(vec![file.display().to_string()]).unwrap(),
        [file]
    );
}

#[cfg(unix)]
#[test]
fn missing_parent_must_not_hide_a_dangling_link() {
    let dir = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink("missing", dir.path().join("alias")).unwrap();
    let alias = dir.path().join("new/../alias");
    assert!(super::check_destination("logging.file", &alias, &dir.path().join("result")).is_err());
}
