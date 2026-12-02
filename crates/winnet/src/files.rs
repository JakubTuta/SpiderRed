//! Files and folders that only some Windows accounts may reach (ADR-020).
//!
//! The backend runs as a service and keeps its data in `%ProgramData%`, where every user can
//! read by default. These helpers close that, and open `endpoint.json` to the people who use
//! the PC.

use std::io::Write;
use std::path::Path;

use crate::ffi::acl;

/// Full control for the system and for administrators. Passed on to what is inside.
const FOLDER_SDDL: &str = "D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";
/// Like the folder, and read-only for users who are signed in at the PC (`IU`).
const SHARED_FILE_SDDL: &str = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;IU)";
/// Only the system and administrators.
const PRIVATE_FILE_SDDL: &str = "D:P(A;;FA;;;SY)(A;;FA;;;BA)";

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
}

/// Who may read a file made by [`write_file`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readers {
    /// Only the system and administrators.
    Administrators,
    /// Administrators, and every user who is signed in at the PC.
    SignedInUsers,
}

/// Creates the folder if needed and limits it to the system and administrators. What is
/// inside inherits that.
pub fn create_private_folder(path: &Path) -> Result<(), FileError> {
    std::fs::create_dir_all(path)?;
    acl::protect(path, FOLDER_SDDL)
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
