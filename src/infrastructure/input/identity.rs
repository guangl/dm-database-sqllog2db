//! Compare existing files by identity and future files by their resolved paths.
use std::io;
use std::path::{Path, PathBuf};
// Retain only the identity, never a handle per file in large directories.
type FileId = (u64, u64);

#[cfg(unix)]
pub(super) fn file_id(path: &Path) -> io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let metadata = path.metadata()?;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
pub(super) fn file_id(path: &Path) -> io::Result<FileId> {
    let handle = winapi_util::Handle::from_path_any(path)?;
    let info = winapi_util::file::information(&handle)?;
    Ok((info.volume_serial_number(), info.file_index()))
}

#[derive(PartialEq, Eq)]
pub(super) enum FileKey {
    Existing(FileId),
    Pending(PathBuf),
}

pub(super) fn destination_key(path: &Path) -> io::Result<FileKey> {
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
