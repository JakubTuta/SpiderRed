//! Files and folders that only some Windows accounts may reach (ADR-037).
//!
//! The backend runs as a service from the install folder, which the installer limits to the
//! system and administrators, and keeps its data in `data` inside it. These helpers close
//! `data` the same way, open `endpoint.json` to the people who use the PC, and let the service
//! check that nobody else can change the program it runs.

use std::io::Write;
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

use crate::ffi::acl;

/// Full control for the system and for administrators. Passed on to what is inside.
const FOLDER_SDDL: &str = "D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";
/// Like the folder, and read-only for users who are signed in at the PC (`IU`).
const SHARED_FILE_SDDL: &str = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;IU)";
/// Only the system and administrators.
const PRIVATE_FILE_SDDL: &str = "D:P(A;;FA;;;SY)(A;;FA;;;BA)";
/// Accounts that may change the install folder: the system, the administrators and the
/// installer service of Windows, which owns `Program Files`.
const TRUSTED_WRITERS: [&str; 5] = [
    "SY",
    "BA",
    "S-1-5-18",
    "S-1-5-32-544",
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464",
];
/// The rights that change a file or folder, as the bits of an access mask: write data, append,
/// write extended attributes, delete a child, write attributes, delete, change the permissions,
/// take ownership, and the generic write and all.
const WRITE_BITS: u32 =
    0x2 | 0x4 | 0x10 | 0x40 | 0x100 | 0x1_0000 | 0x4_0000 | 0x8_0000 | 0x4000_0000 | 0x1000_0000;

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
    /// Something that is not ours is in the way of the folder, so it was not used.
    #[error("the folder is taken by something that is not safe to use")]
    Unsafe,
    /// An account other than the system and the administrators could change the file or folder.
    #[error("{path} could be changed by {who}")]
    NotLocked {
        /// The file or folder.
        path: String,
        /// Who could change it, for example an owner or a group of users.
        who: String,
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

/// What is at the place where a folder should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    /// Nothing.
    Nothing,
    /// A real folder.
    Folder,
    /// A junction or a symbolic link. Whatever it points at is not ours to change.
    Link,
    /// A file.
    File,
}

/// Looks at what is at `path` without following a link.
fn look_at(path: &Path) -> Result<Found, FileError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Found::Nothing),
        Err(error) => return Err(error.into()),
    };
    Ok(
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            Found::Link
        } else if metadata.is_dir() {
            Found::Folder
        } else {
            Found::File
        },
    )
}

/// Whether `path` is a real folder (not a link) that the system, an administrator or this
/// program's own account owns. Whoever owns a folder can change who may use it, so only such a
/// folder is trusted with data that the service reads.
pub fn is_trusted_folder(path: &Path) -> Result<bool, FileError> {
    Ok(look_at(path)? == Found::Folder && acl::owner_is_trusted(path)?)
}

/// Makes the folder and limits it to the system and administrators. What is inside inherits that.
///
/// The folder is made with its permissions in the same step, so there is no moment when it is
/// open to others. One that is already there is used when it is a real folder owned by the
/// system, an administrator or this program's own account. A junction or link in its place is
/// removed (what it points at is left alone) and the folder is made anew. Anything else is
/// refused.
pub fn create_private_folder(path: &Path) -> Result<(), FileError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    for _ in 0..2 {
        if acl::create_new_folder(path, FOLDER_SDDL)? {
            return Ok(());
        }
        match look_at(path)? {
            Found::Folder if acl::owner_is_trusted(path)? => {
                return acl::protect(path, FOLDER_SDDL);
            }
            Found::Link => {
                tracing::warn!("a link was in the way of a data folder and was removed");
                // A junction goes like an empty folder, a file link like a file. Neither
                // follows the link.
                std::fs::remove_dir(path)
                    .or_else(|_| std::fs::remove_file(path))
                    .map_err(FileError::from)?;
            }
            // It went away between the two steps. Try to make it again.
            Found::Nothing => {}
            Found::Folder | Found::File => return Err(FileError::Unsafe),
        }
    }
    Err(FileError::Unsafe)
}

/// Checks that only the system and the administrators can change the program at `executable`
/// and the folder it is in. The service calls this before it starts, because it runs as the
/// system: a program file that any user could replace would hand that user the system.
///
/// Both the folder and the file must be owned by a trusted account and give no right to write,
/// delete or change permissions to anyone else.
pub fn check_install_is_locked(executable: &Path) -> Result<(), FileError> {
    let folder = executable.parent().ok_or(FileError::Unsafe)?;
    for path in [folder, executable] {
        if !acl::owner_is_trusted(path)? {
            return Err(FileError::NotLocked {
                path: path.display().to_string(),
                who: "its owner".to_owned(),
            });
        }
        let writers = writers_in_sddl(&acl::dacl_sddl(path)?);
        if !writers.is_empty() {
            return Err(FileError::NotLocked {
                path: path.display().to_string(),
                who: writers.join(", "),
            });
        }
    }
    Ok(())
}

/// The accounts in the permission list `sddl` that can change the file or folder, other than
/// the trusted ones. An entry that only passes on to what is inside does not count, and neither
/// does one that refuses. A right the text does not make clear counts as a right to change.
fn writers_in_sddl(sddl: &str) -> Vec<String> {
    let Some(list) = sddl.strip_prefix("D:") else {
        // No list at all means everyone may do everything.
        return vec!["everyone".to_owned()];
    };
    if list.contains("NO_ACCESS_CONTROL") {
        return vec!["everyone".to_owned()];
    }
    let mut writers = Vec::new();
    let mut depth = 0_u32;
    let mut entry = String::new();
    for character in list.chars() {
        match character {
            '(' => {
                depth += 1;
                if depth > 1 {
                    entry.push(character);
                }
            }
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    if let Some(who) = writer_of_entry(&entry) {
                        writers.push(who);
                    }
                    entry.clear();
                } else {
                    entry.push(character);
                }
            }
            _ if depth > 0 => entry.push(character),
            _ => {}
        }
    }
    writers
}

/// The account of one entry (`type;flags;rights;;;account`) when it lets an untrusted account
/// change something.
fn writer_of_entry(entry: &str) -> Option<String> {
    let mut parts = entry.splitn(7, ';');
    let (kind, flags, rights) = (parts.next()?, parts.next()?, parts.next()?);
    let account = parts.nth(2)?;
    // Allowing entries only: "A", conditional "XA" and the object kind "OA".
    if !matches!(kind, "A" | "XA" | "OA") || flags.contains("IO") {
        return None;
    }
    if TRUSTED_WRITERS.contains(&account) || rights_mask(rights) & WRITE_BITS == 0 {
        return None;
    }
    Some(account.to_owned())
}

/// The access mask that the rights text of an entry stands for: hex digits, or pairs of letters.
fn rights_mask(rights: &str) -> u32 {
    if let Some(hex) = rights.strip_prefix("0x") {
        return u32::from_str_radix(hex, 16).unwrap_or(u32::MAX);
    }
    let mut mask = 0_u32;
    let mut letters = rights.as_bytes().chunks(2);
    for pair in &mut letters {
        mask |= match pair {
            // The file rights of the whole entry.
            b"FA" => 0x001f_01ff,
            b"FR" => 0x0012_0089,
            b"FW" => 0x0010_0116,
            b"FX" => 0x0012_00a0,
            // Generic rights.
            b"GA" => 0x1000_0000,
            b"GW" => 0x4000_0000,
            b"GR" => 0x8000_0000,
            b"GX" => 0x2000_0000,
            // Single rights, by the bit they stand for.
            b"CC" => 0x1,
            b"DC" => 0x2,
            b"LC" => 0x4,
            b"SW" => 0x8,
            b"RP" => 0x10,
            b"WP" => 0x20,
            b"DT" => 0x40,
            b"LO" => 0x80,
            b"CR" => 0x100,
            b"SD" => 0x1_0000,
            b"RC" => 0x2_0000,
            b"WD" => 0x4_0000,
            b"WO" => 0x8_0000,
            _ => u32::MAX,
        };
    }
    mask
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

    const TRUSTED_INSTALLER: &str =
        "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

    #[test]
    fn finds_no_writer_in_a_folder_for_the_system_and_administrators() {
        assert!(writers_in_sddl("D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)").is_empty());
    }

    #[test]
    fn lets_users_read_and_run_but_not_change() {
        for rights in ["0x1200a9", "FRFX", "GXGR"] {
            let text = format!("D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;{rights};;;BU)");
            assert!(writers_in_sddl(&text).is_empty(), "{rights}");
        }
    }

    #[test]
    fn finds_the_users_who_may_change_a_folder_on_another_drive() {
        // What a folder on a data drive inherits from the drive: signed-in users may modify.
        let text = "D:AI(A;OICIID;FA;;;BA)(A;OICIID;FA;;;SY)(A;OICIID;0x1301bf;;;AU)(A;OICIID;0x1200a9;;;BU)";
        assert_eq!(writers_in_sddl(text), ["AU"]);
    }

    #[test]
    fn accepts_the_default_permissions_of_program_files() {
        let text = format!(
            "D:PAI(A;;FA;;;{TRUSTED_INSTALLER})(A;CIIO;FA;;;{TRUSTED_INSTALLER})(A;;FA;;;SY)(A;OICIIO;GA;;;SY)(A;;FA;;;BA)\
             (A;OICIIO;GA;;;BA)(A;;0x1200a9;;;BU)(A;OICIIO;GXGR;;;BU)(A;;0x1200a9;;;AC)\
             (A;OICIIO;GXGR;;;AC)(A;OICIIO;GA;;;CO)"
        );
        assert!(writers_in_sddl(&text).is_empty());
    }

    #[test]
    fn finds_a_single_account_that_may_write() {
        let text = "D:(A;;FA;;;SY)(A;;FA;;;S-1-5-21-1-2-3-1001)";
        assert_eq!(writers_in_sddl(text), ["S-1-5-21-1-2-3-1001"]);
        assert_eq!(writers_in_sddl("D:(A;;GW;;;BU)"), ["BU"]);
        assert_eq!(writers_in_sddl("D:(A;;0x100116;;;WD)"), ["WD"]);
        // Changing the permissions or taking ownership is as good as writing.
        assert_eq!(writers_in_sddl("D:(A;;WD;;;BU)"), ["BU"]);
        assert_eq!(writers_in_sddl("D:(A;;WO;;;BU)"), ["BU"]);
    }

    #[test]
    fn ignores_entries_that_refuse_or_only_pass_on() {
        assert!(writers_in_sddl("D:(D;;FA;;;BU)(A;;FA;;;SY)").is_empty());
        assert!(writers_in_sddl("D:(A;OICIIO;GA;;;BU)").is_empty());
    }

    #[test]
    fn counts_a_right_it_cannot_read_and_a_missing_list_as_writing() {
        assert_eq!(writers_in_sddl("D:(A;;ZZ;;;BU)"), ["BU"]);
        assert_eq!(writers_in_sddl("D:(A;;0xnot;;;BU)"), ["BU"]);
        assert_eq!(writers_in_sddl("D:NO_ACCESS_CONTROL"), ["everyone"]);
        assert_eq!(writers_in_sddl(""), ["everyone"]);
    }

    #[test]
    fn reads_an_entry_with_a_condition() {
        assert!(writers_in_sddl("D:(XA;;FX;;;BU;(@User.Title==\"PM\"))").is_empty());
        assert_eq!(
            writers_in_sddl("D:(XA;;FA;;;BU;(@User.Title==\"PM\"))"),
            ["BU"]
        );
    }

    #[test]
    fn an_empty_list_lets_nobody_in() {
        assert!(writers_in_sddl("D:PAI").is_empty());
    }
}
