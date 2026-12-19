use crate::model::Inventory;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn snapshot_path(state_dir: &Path) -> PathBuf {
    state_dir.join("snapshot.json")
}

pub fn load_snapshot(state_dir: &Path) -> Option<Inventory> {
    let path = snapshot_path(state_dir);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Atomically writes `snapshot.json` via a uniquely named same-directory temp file
/// created exclusively with `create_new(true)` (never follows symlinks) and mode `0600`,
/// calls `sync_all()`, and atomically renames over `snapshot.json`.
pub fn write_snapshot_atomic(state_dir: &Path, inv: &Inventory) -> Result<PathBuf, String> {
    fs::create_dir_all(state_dir)
        .map_err(|e| format!("create state dir {}: {e}", state_dir.display()))?;
    let target = snapshot_path(state_dir);

    let payload = serde_json::to_vec_pretty(inv).map_err(|e| format!("serialize snapshot: {e}"))?;

    let (tmp, mut file) = create_exclusive_temp(state_dir)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = file.set_permissions(fs::Permissions::from_mode(0o600)) {
            drop(file);
            let _ = fs::remove_file(&tmp);
            return Err(format!(
                "set 0600 permissions on temp snapshot {}: {e}",
                tmp.display()
            ));
        }
    }

    if let Err(e) = file
        .write_all(&payload)
        .and_then(|_| file.write_all(b"\n"))
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(format!("write temp snapshot: {e}"));
    }
    drop(file);

    fs::rename(&tmp, &target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("rename snapshot into {}: {e}", target.display())
    })?;

    // Best-effort parent directory fsync for crash durability.
    #[cfg(unix)]
    if let Ok(dir_f) = File::open(state_dir) {
        let _ = dir_f.sync_all();
    }

    Ok(target)
}

fn create_exclusive_temp(state_dir: &Path) -> Result<(PathBuf, File), String> {
    let pid = std::process::id();
    for attempt in 0u32..32 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = state_dir.join(format!(".snapshot.json.tmp.{pid}.{nanos}.{attempt}"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "create exclusive temp snapshot {}: {e}",
                    tmp.display()
                ));
            }
        }
    }
    Err("failed to allocate unique temp snapshot filename after 32 attempts".to_string())
}
