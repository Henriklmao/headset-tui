use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn write_atomic(path: &Path, content: &[u8]) -> io::Result<()> {
    let existing = fs::symlink_metadata(path)
        .ok()
        .filter(|metadata| metadata.file_type().is_file());
    write_atomic_with_permissions(path, content, existing.map(|m| m.permissions()))
}

pub(crate) fn write_atomic_with_permissions(
    path: &Path,
    content: &[u8],
    permissions: Option<fs::Permissions>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let (temp_path, mut file) = create_temp(parent, file_name, permissions.as_ref())?;
    if let Some(permissions) = permissions
        && let Err(err) = fs::set_permissions(&temp_path, permissions)
    {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }
    let result = file.write_all(content).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp_path, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

fn temp_path_for(parent: &Path, file_name: &OsStr, counter: u64) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(file_name);
    name.push(format!(".tmp.{}.{counter}", std::process::id()));
    parent.join(name)
}

fn create_temp(
    parent: &Path,
    file_name: &OsStr,
    permissions: Option<&fs::Permissions>,
) -> io::Result<(PathBuf, File)> {
    for _ in 0..128 {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = temp_path_for(parent, file_name, counter);
        match open_new(&candidate, permissions) {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a temporary file",
    ))
}

#[cfg(unix)]
fn open_new(path: &Path, permissions: Option<&fs::Permissions>) -> io::Result<File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mode = permissions.map_or(0o666, |permissions| permissions.mode() & 0o7777);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
}

#[cfg(not(unix))]
fn open_new(path: &Path, permissions: Option<&fs::Permissions>) -> io::Result<File> {
    let _ = permissions;
    OpenOptions::new().write(true).create_new(true).open(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn write_atomic_replaces_content_and_cleans_up_temp_files() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("state");
        fs::write(&path, "old").unwrap();

        write_atomic(&path, b"new").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        let entries: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(entries.len(), 1, "no temporary file should remain");
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_replaces_a_symlink_destination_without_touching_its_target() {
        use std::os::unix::fs::symlink;

        let dir = tempdir().unwrap();
        let victim = dir.path().join("victim");
        let target = dir.path().join("state");
        fs::write(&victim, "victim").unwrap();
        symlink(&victim, &target).unwrap();

        write_atomic(&target, b"new").unwrap();

        assert_eq!(fs::read_to_string(&victim).unwrap(), "victim");
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        assert!(!fs::symlink_metadata(&target).unwrap().file_type().is_symlink());
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_preserves_existing_file_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempdir().unwrap();
        let path = dir.path().join("state");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();

        write_atomic(&path, b"new").unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
