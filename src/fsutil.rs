use crate::i18n::{Lang, f};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum number of backups kept per file.
pub const MAX_BACKUPS: usize = 5;
const BACKUP_DIR: &str = ".opencode-backups";

static COUNTER: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let from: Vec<u16> = from
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let to: Vec<u16> = to
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let ok = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::rename(from, to)
}

fn temp_path(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{name}.tmp-{}-{n}", std::process::id()))
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
}

/// Write `text` to `path` through a temporary file in the same directory and replace the
/// original atomically. Keeps the permissions of the existing file.
pub fn atomic_write(path: &Path, text: &str, lang: Lang) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| {
            f(
                lang,
                "err.create_dir",
                &[&parent.display().to_string(), &e.to_string()],
            )
        })?;
    }
    let perms = fs::metadata(path).ok().map(|m| m.permissions());
    let tmp = temp_path(path);
    let write_err = |e: std::io::Error| {
        let _ = fs::remove_file(&tmp);
        f(
            lang,
            "err.write",
            &[&path.display().to_string(), &e.to_string()],
        )
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| {
            f(
                lang,
                "err.write",
                &[&path.display().to_string(), &e.to_string()],
            )
        })?;
    file.write_all(text.as_bytes()).map_err(write_err)?;
    file.sync_all().map_err(write_err)?;
    drop(file);
    if let Some(p) = perms {
        let _ = fs::set_permissions(&tmp, p);
    }
    replace_file(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        f(
            lang,
            "err.write",
            &[&path.display().to_string(), &e.to_string()],
        )
    })
}

fn backup_dir(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    parent.join(BACKUP_DIR)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into())
}

/// Backups of `path`, newest first.
pub fn list_backups(path: &Path) -> Vec<PathBuf> {
    let dir = backup_dir(path);
    let prefix = format!("{}.", file_name(path));
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(&prefix) && n.ends_with(".bak"))
        .collect();
    names.sort();
    names.reverse();
    names.into_iter().map(|n| dir.join(n)).collect()
}

/// Copy the current content of `path` to a backup file before it is overwritten.
/// Keeps at most `MAX_BACKUPS - 1` older backups. Backups are stored in `.opencode-backups`
/// next to the file with owner-only access (0700/0600 on Unix).
pub fn backup_file(path: &Path, lang: Lang) -> Result<Option<PathBuf>, String> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(f(
                lang,
                "err.read",
                &[&path.display().to_string(), &e.to_string()],
            ));
        }
    };
    let dir = backup_dir(path);
    fs::create_dir_all(&dir).map_err(|e| {
        f(
            lang,
            "err.create_dir",
            &[&dir.display().to_string(), &e.to_string()],
        )
    })?;
    #[cfg(unix)]
    set_mode(&dir, 0o700);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = file_name(path);
    let backup = dir.join(format!("{name}.{nanos:019}.bak"));
    fs::write(&backup, &bytes).map_err(|e| {
        f(
            lang,
            "err.write",
            &[&backup.display().to_string(), &e.to_string()],
        )
    })?;
    #[cfg(unix)]
    set_mode(&backup, 0o600);
    let old = list_backups(path);
    for stale in old.into_iter().skip(MAX_BACKUPS) {
        let _ = fs::remove_file(stale);
    }
    Ok(Some(backup))
}

/// Replace `target` with the content of `backup`, keeping a backup of the current content.
pub fn restore_backup(text: &str, target: &Path, lang: Lang) -> Result<(), String> {
    backup_file(target, lang)?;
    atomic_write(target, text, lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "occ-fsutil-{tag}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn atomic_write_creates_and_replaces_without_temp_files() {
        let dir = temp_dir("atomic");
        let path = dir.join("opencode.jsonc");
        let lang = Lang::all()[0];
        atomic_write(&path, "first\n", lang).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "first\n");
        atomic_write(&path, "second\n", lang).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "second\n");
        let leftovers: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_a_limited_number_of_backups_and_restores() {
        let dir = temp_dir("backup");
        let path = dir.join("opencode.json");
        let lang = Lang::all()[0];
        for i in 0..(MAX_BACKUPS + 3) {
            atomic_write(&path, &format!("v{i}\n"), lang).unwrap();
            // make each timestamp different so names are ordered
            std::thread::sleep(std::time::Duration::from_millis(2));
            backup_file(&path, lang).unwrap();
        }
        let backups = list_backups(&path);
        assert_eq!(backups.len(), MAX_BACKUPS);
        // The newest backup has the current content.
        assert_eq!(
            fs::read_to_string(&backups[0]).unwrap(),
            format!("v{}\n", MAX_BACKUPS + 2)
        );
        // Restore the oldest kept backup and keep a backup of the current content.
        let oldest = backups.last().unwrap().clone();
        let expected = fs::read_to_string(&oldest).unwrap();
        restore_backup(&fs::read_to_string(&oldest).unwrap(), &path, lang).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(list_backups(&path).len(), MAX_BACKUPS);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_has_no_backup() {
        let dir = temp_dir("nobackup");
        let path = dir.join("new.json");
        assert!(backup_file(&path, Lang::all()[0]).unwrap().is_none());
        assert!(list_backups(&path).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_read_failure_is_not_a_missing_file() {
        let dir = temp_dir("read-error");
        fs::create_dir_all(&dir).unwrap();
        assert!(backup_file(&dir, Lang::all()[0]).is_err());
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn failed_replace_keeps_original() {
        let dir = temp_dir("fail");
        let path = dir.join("data.txt");
        let lang = Lang::all()[0];
        atomic_write(&path, "original", lang).unwrap();
        // Making the target a directory makes replace fail.
        let blocker = dir.join("blocked.txt");
        fs::create_dir_all(&blocker).unwrap();
        fs::write(blocker.join("child"), "x").unwrap();
        assert!(atomic_write(&blocker, "new", lang).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        let leftovers: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}
