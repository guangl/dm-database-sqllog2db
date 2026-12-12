//! Resolve file aliases before opening any application log, error log or exporter.
use crate::config::Config;
use crate::error::{ConfigError, Error, Result};
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

// Retain only the identity, never a handle per file in large directories.
type FileId = (u64, u64);

#[cfg(unix)]
fn file_id(path: &Path) -> io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let metadata = path.metadata()?;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
fn file_id(path: &Path) -> io::Result<FileId> {
    let handle = winapi_util::Handle::from_path_any(path)?;
    let info = winapi_util::file::information(&handle)?;
    Ok((info.volume_serial_number(), info.file_index()))
}

#[derive(Clone, Copy)]
pub(crate) enum Purpose {
    Export,
    Stats,
}

#[derive(PartialEq, Eq)]
enum FileKey {
    Existing(FileId),
    Pending(PathBuf),
}

struct Destination<'a> {
    field: &'static str,
    path: &'a Path,
    key: FileKey,
}

impl Destination<'_> {
    fn conflict(&self, kind: &str, other: &Path) -> Error {
        ConfigError::InvalidValue {
            field: self.field.into(),
            value: self.path.display().to_string(),
            reason: format!("output refers to {kind} '{}'", other.display()),
        }
        .into()
    }
}

fn destination_key(path: &Path) -> io::Result<FileKey> {
    match file_id(path) {
        Ok(id) => return Ok(FileKey::Existing(id)),
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => {}
        Err(e) => return Err(e),
    }
    // Creating a missing parent can make "new/../input.log" resolve to
    // an existing input. Check the eventual destination as well.
    let name = destination_name(path)?;
    match file_id(&name) {
        Ok(id) => Ok(FileKey::Existing(id)),
        Err(e) if e.kind() == io::ErrorKind::NotFound && !name.is_symlink() => {
            // New files have no stable identity yet. On commonly
            // case-insensitive platforms, reject case-only collisions too.
            #[cfg(any(windows, target_os = "macos"))]
            let name = {
                let mut key = name.into_os_string();
                key.make_ascii_lowercase();
                PathBuf::from(key)
            };
            Ok(FileKey::Pending(name))
        }
        Err(e) => Err(e),
    }
}

// Resolve existing parent symlinks while allowing not-yet-created subdirectories.
fn destination_name(path: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut parent = absolute.as_path();
    while !parent.try_exists()? {
        let Some(next) = parent.parent() else { break };
        parent = next;
    }
    let mut name = parent.canonicalize()?;
    for component in absolute
        .strip_prefix(parent)
        .expect("ancestor")
        .components()
    {
        if component == std::path::Component::ParentDir {
            name.pop();
        } else {
            name.push(component);
        }
    }
    Ok(name)
}

fn destinations(cfg: &Config, purpose: Purpose) -> Result<Vec<Destination<'_>>> {
    let mut destinations: Vec<Destination<'_>> = Vec::new();
    let output = match purpose {
        Purpose::Export => cfg.exporter.output_file(),
        Purpose::Stats => None,
    };
    for (field, path) in [
        (
            "logging.file",
            cfg.logging.as_ref().and_then(|log| log.file.as_deref()),
        ),
        (
            "error.file",
            cfg.error.as_ref().map(|log| log.file.as_str()),
        ),
        ("exporter.file", output),
    ] {
        let Some(path) = path.map(Path::new) else {
            continue;
        };
        let key = destination_key(path).map_err(|e| ConfigError::InvalidValue {
            field: field.into(),
            value: path.display().to_string(),
            reason: crate::infrastructure::io_diagnostic::describe(&e),
        })?;
        let target = Destination { field, path, key };
        for other in &destinations {
            if target.key == other.key {
                return Err(target.conflict(other.field, other.path));
            }
        }
        destinations.push(target);
    }
    Ok(destinations)
}

/// Keep the first sorted path to a file. Check all aliases before deduplication:
/// an explicitly named input must never disappear as an implicit diagnostic log.
pub(super) fn resolve(
    cfg: &Config,
    purpose: Purpose,
    paths: Vec<PathBuf>,
    explicit: &HashSet<PathBuf>,
    config_path: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    let targets = destinations(cfg, purpose)?;
    if let Some(path) = config_path
        && path.try_exists()?
    {
        let id = file_id(path)?;
        for target in &targets {
            if target.key == FileKey::Existing(id) {
                return Err(target.conflict("configuration file", path));
            }
        }
    }
    let mut seen = HashSet::with_capacity(paths.len());
    let mut inputs = Vec::with_capacity(paths.len());
    for path in paths {
        let id = file_id(&path).map_err(|e| crate::error::ParserError::InvalidPath {
            path: path.clone(),
            reason: crate::infrastructure::io_diagnostic::describe(&e),
            line_number: None,
        })?;
        if let Some(target) = targets.iter().find(|t| t.key == FileKey::Existing(id)) {
            // A diagnostic file inside a directory/glob is expected. Reject
            // distinct names (including hard links) that alias that same file.
            if target.field != "exporter.file"
                && !explicit.contains(&path)
                && same_entry(&path, target.path)?
            {
                continue;
            }
            return Err(target.conflict("input file", &path));
        }
        if seen.insert(id) {
            inputs.push(path);
        }
    }
    #[cfg(unix)]
    if inputs.is_empty()
        && matches!(purpose, Purpose::Export)
        && let Ok(id) = file_id(Path::new(super::STDIN))
    {
        for target in &targets {
            if target.key == FileKey::Existing(id) {
                return Err(target.conflict("input file", Path::new(super::STDIN)));
            }
        }
    }
    Ok(inputs)
}

fn same_entry(a: &Path, b: &Path) -> io::Result<bool> {
    if a == b {
        return Ok(true);
    }
    let a = std::path::absolute(a)?;
    let b = std::path::absolute(b)?;
    Ok(a.file_name() == b.file_name()
        && a.parent().map(Path::canonicalize).transpose()?
            == b.parent().map(Path::canonicalize).transpose()?)
}
