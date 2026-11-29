//! Where the WLAN network kept between starts lives: a file of the
//! recovery's own on /metadata, beside its settings, which every phone
//! here has, which needs no screen lock to open, and which is there
//! before the data partition opens. The file holds a password, so it is
//! kept to root alone, as the kept screen lock beside it is. What the
//! file holds is [`Saved`]; this is only where it is kept.

use anyhow::{Context, Result};
use skyward_net::saved::Saved;
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// The partition the file is on. The recovery mounts it read-only, as
/// the phone's own recovery does, so it is made writable for as long as
/// a write takes and then read-only again.
const METADATA: &str = "/metadata";

/// Where the network is kept: beside the recovery's own settings.
pub const FILE: &str = "/metadata/skyward/wifi.json";

/// What a write goes into first, to be moved over the file whole.
const WRITING: &str = "/metadata/skyward/wifi.json.new";

/// The network kept from before, where one is kept.
///
/// /metadata is not mounted for much of the recovery's life, so it is
/// mounted for the moment this takes, as the kept screen lock is read.
/// A file missing, or one that does not read as a network, is none kept;
/// why it did not read goes to the kernel log.
pub fn read() -> Option<Saved> {
    let at = Path::new(METADATA);
    let mounted = skyward_block::mount::is_mount_point(at).unwrap_or(false);
    if !mounted && skyward_block::mount::mount_ro(&Path::new(skyward_block::BY_NAME).join("metadata"), at).is_err() {
        return None;
    }
    let kept = match std::fs::read_to_string(FILE) {
        Ok(text) => match Saved::read(&text) {
            Ok(saved) => Some(saved),
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("{FILE} does not read as a network, and is left alone: {e:#}"));
                None
            }
        },
        Err(_) => None,
    };
    if !mounted {
        let _ = skyward_block::mount::umount(at);
    }
    kept
}

/// Do `work` with the partition writable, and read-only again
/// afterwards, mounted for the moment where it is not mounted, as the
/// kept screen lock's writes are.
fn writable<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    let at = Path::new(METADATA);
    let mounted = skyward_block::mount::is_mount_point(at)?;
    if !mounted {
        skyward_block::mount::mount_ro(&Path::new(skyward_block::BY_NAME).join("metadata"), at).context("mount /metadata")?;
    }
    skyward_block::mount::remount_writable(at, true).context("make /metadata writable")?;
    let done = work();
    let _ = skyward_block::mount::remount_writable(at, false);
    if !mounted {
        let _ = skyward_block::mount::umount(at);
    }
    done
}

/// Keep `saved` for the starts that follow: into a file beside its own,
/// flushed, then moved over it, and kept to root alone, for the
/// password it holds.
pub fn write(saved: &Saved) -> Result<()> {
    writable(|| {
        let at = Path::new(FILE);
        if let Some(dir) = at.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("make {}", dir.display()))?;
        }
        let mut file = File::create(WRITING).with_context(|| format!("make {WRITING}"))?;
        file.write_all(saved.text().as_bytes()).with_context(|| format!("write {WRITING}"))?;
        file.sync_all().with_context(|| format!("write {WRITING}"))?;
        std::fs::rename(WRITING, FILE).with_context(|| format!("move {WRITING} over {FILE}"))?;
        std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o600)).with_context(|| format!("keep {} to root alone", at.display()))?;
        if let Some(dir) = at.parent() {
            File::open(dir).and_then(|folder| folder.sync_all()).with_context(|| format!("write {}", dir.display()))?;
        }
        Ok(())
    })
}

/// Forget the network kept from before, if there is one.
pub fn forget() -> Result<()> {
    writable(|| match std::fs::remove_file(FILE) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("remove {FILE}")),
    })
}
