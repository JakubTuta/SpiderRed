//! Files and folders that only some Windows accounts may reach (ADR-020).
//!
//! The backend runs as a service and keeps its data in `%ProgramData%`, where every user can
//! read by default. These helpers close that, and open `endpoint.json` to the people who use
//! the PC.

use std::io::Write;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

use crate::ffi::acl;

/// Full control for the system and for administrators. Passed on to what is inside.
const FOLDER_SDDL: &str = "D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";
/// Like the folder, and read-only for users who are signed in at the PC (`IU`).
const SHARED_FILE_SDDL: &str = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;IU)";
/// Only the system and administrators.
const PRIVATE_FILE_SDDL: &str = "D:P(A;;FA;;;SY)(A;;FA;;;BA)";
/// How often a folder in the way is moved aside before giving up. Moving it aside and making
/// the new one are two steps, so somebody who keeps putting a new folder in the way can win a
/// round, but not many.
const FOLDER_TRIES: usize = 3;

/// Why a file or folder could not be prepared.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// An ordinary file system error.
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    /// A Windows security call failed.
    #[error("{operation} failed with error {code}")]
    Os {
        /// The Windows function that failed.
        operation: &'static str,
        /// Its error number.
        code: u32,
    },
    /// Something that is not ours keeps being in the way of the folder, so it was not used.
    #[error("the folder is taken by something that is not safe to use")]
    Unsafe,
}

/// Who may read a file made by [`write_file`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readers {
    /// Only the system and administrators.
    Administrators,
    /// Administrators, and every user who is signed in at the PC.
    SignedInUsers,
}

/// What a folder that is already in place can be trusted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderVerdict {
    /// A real folder made by this program, the system or an administrator.
    Safe,
    /// A junction or a symbolic link. Whatever it points at is not ours to change.
    Link,
    /// A file, not a folder.
    NotAFolder,
    /// A folder whose owner could be any user, who could then change who may use it.
    ForeignOwner,
}

/// Decides about a folder. `owner_is_trusted` is only asked for a real folder, because asking
/// about a link would answer for whatever the link points at.
fn folder_verdict(
    is_folder: bool,
    is_link: bool,
    owner_is_trusted: impl FnOnce() -> Result<bool, FileError>,
) -> Result<FolderVerdict, FileError> {
    if is_link {
        return Ok(FolderVerdict::Link);
    }
    if !is_folder {
        return Ok(FolderVerdict::NotAFolder);
    }
    Ok(if owner_is_trusted()? {
        FolderVerdict::Safe
    } else {
        FolderVerdict::ForeignOwner
    })
}

/// Looks at what is at `path` without following a link. `None` when nothing is there.
fn look_at(path: &Path) -> Result<Option<FolderVerdict>, FileError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let is_link = metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0;
    folder_verdict(metadata.is_dir(), is_link, || acl::owner_is_trusted(path)).map(Some)
}

/// Gets whatever is at `path` out of the way. A link is removed (what it points at is left
/// alone). A file or a folder is renamed, so nothing is deleted that somebody may want to see.
fn set_aside(path: &Path, verdict: FolderVerdict) -> Result<(), FileError> {
    if verdict == FolderVerdict::Link {
        // A junction is removed like an empty folder, a file link like a file. Neither follows
        // the link.
        return std::fs::remove_dir(path)
            .or_else(|_| std::fs::remove_file(path))
            .map_err(FileError::from);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    std::fs::rename(path, path.with_file_name(format!("{name}.untrusted-{now}")))?;
    Ok(())
}

/// Makes the folder and limits it to the system and administrators. What is inside inherits that.
///
/// The folder holds data that a service running as the system reads and writes, and
/// `%ProgramData%` lets every user make folders. So a folder that is already there is only
/// used when it is a real folder owned by the system, an administrator or this program's own
/// account. Anything else (a junction into another place, a file, a folder some user made) is
/// moved aside and a new folder takes its place. A new folder is made with its permissions in
/// the same step, so there is no moment when it is open to others.
pub fn create_private_folder(path: &Path) -> Result<(), FileError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    for _ in 0..FOLDER_TRIES {
        if acl::create_new_folder(path, FOLDER_SDDL)? {
            return Ok(());
        }
        match look_at(path)? {
            Some(FolderVerdict::Safe) => return acl::protect(path, FOLDER_SDDL),
            Some(verdict) => {
                tracing::warn!(?verdict, "a data folder was in the way and was moved aside");
                set_aside(path, verdict)?;
            }
            // It went away between the two steps. Try to make it again.
            None => {}
        }
    }
    Err(FileError::Unsafe)
}

/// Writes `contents` to a new file, replacing a file that was there. The file is created
/// with its permissions already set, so nobody can read it in between.
pub fn write_file(path: &Path, contents: &[u8], readers: Readers) -> Result<(), FileError> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let sddl = match readers {
        Readers::Administrators => PRIVATE_FILE_SDDL,
        Readers::SignedInUsers => SHARED_FILE_SDDL,
    };
    let mut file = acl::create_new(path, sddl)?;
    file.write_all(contents)?;
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusts_a_real_folder_only_when_its_owner_is_trusted() {
        assert_eq!(
            folder_verdict(true, false, || Ok(true)).unwrap(),
            FolderVerdict::Safe
        );
        assert_eq!(
            folder_verdict(true, false, || Ok(false)).unwrap(),
            FolderVerdict::ForeignOwner
        );
    }

    #[test]
    fn never_asks_about_the_owner_of_a_link_or_a_file() {
        let must_not_ask = || -> Result<bool, FileError> { panic!("asked about the owner") };
        assert_eq!(
            folder_verdict(true, true, must_not_ask).unwrap(),
            FolderVerdict::Link
        );
        assert_eq!(
            folder_verdict(false, true, must_not_ask).unwrap(),
            FolderVerdict::Link
        );
        assert_eq!(
            folder_verdict(false, false, must_not_ask).unwrap(),
            FolderVerdict::NotAFolder
        );
    }
}
