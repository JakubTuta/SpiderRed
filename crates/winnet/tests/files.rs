//! Tests of the file permission helpers against the real Windows APIs.
//!
//! The tests do not run elevated, so a folder that only administrators may reach cannot be
//! used for anything else after it is made. The permissions are read back as SDDL text,
//! which does not depend on the language of Windows.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use spiderred_winnet::files::{
    FileError, Readers, check_install_is_locked, create_private_folder, write_file,
};

/// `FILE_ATTRIBUTE_REPARSE_POINT`: set on junctions and symbolic links.
const REPARSE_POINT: u32 = 0x400;

/// A new empty folder for one test, removed at the end.
struct TempFolder(PathBuf);

impl TempFolder {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("spiderred-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        // The folder under test may have been locked against us. Its owner can always
        // change who may reach it, so give ourselves access back before cleaning up.
        // A folder made inside does not inherit from this one, so each needs its own grant.
        if let Ok(user) = std::env::var("USERNAME") {
            let inside = std::fs::read_dir(&self.0)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path());
            for path in std::iter::once(self.0.clone()).chain(inside) {
                let _ = Command::new("icacls")
                    .arg(path)
                    .arg("/grant")
                    .arg(format!("{user}:(OI)(CI)F"))
                    .output();
            }
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The permissions of `path` as SDDL text, for example `D:P(A;;FA;;;SY)`.
fn sddl(path: &Path) -> String {
    // Tests run side by side, so every call needs its own scratch file.
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let saved = std::env::temp_dir().join(format!(
        "spiderred-acl-{}-{}.txt",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let status = Command::new("icacls")
        .arg(path)
        .arg("/save")
        .arg(&saved)
        .output()
        .expect("icacls runs");
    assert!(status.status.success(), "icacls failed");
    let bytes = std::fs::read(&saved).unwrap();
    let _ = std::fs::remove_file(&saved);
    // UTF-16, two lines: the name, then the SDDL.
    let (pairs, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    let text = String::from_utf16_lossy(&units);
    text.lines()
        .find(|line| line.starts_with("D:"))
        .unwrap_or_default()
        .to_owned()
}

fn entries(sddl: &str) -> usize {
    sddl.matches("(A;").count()
}

#[test]
fn limits_a_folder_to_the_system_and_administrators() {
    let parent = TempFolder::new("folder");
    let folder = parent.0.join("data");
    create_private_folder(&folder).unwrap();
    // A second call on an existing folder works too.
    create_private_folder(&folder).unwrap();

    let text = sddl(&folder);
    assert!(text.starts_with("D:P"), "{text}");
    assert!(text.contains(";;;SY)"), "{text}");
    assert!(text.contains(";;;BA)"), "{text}");
    assert_eq!(entries(&text), 2, "{text}");
    // What is made inside inherits this.
    assert!(text.contains("OICI"), "{text}");
}

#[test]
fn writes_a_file_that_signed_in_users_may_read() {
    let folder = TempFolder::new("shared");
    let file = folder.0.join("endpoint.json");

    write_file(&file, b"first", Readers::SignedInUsers).unwrap();
    write_file(&file, b"second", Readers::SignedInUsers).unwrap();

    // This test runs as a signed-in user, so it can read the file.
    assert_eq!(std::fs::read(&file).unwrap(), b"second");
    let text = sddl(&file);
    assert!(text.starts_with("D:P"), "{text}");
    assert!(text.contains(";;;IU)"), "{text}");
    assert!(text.contains(";;;SY)"), "{text}");
    assert!(text.contains(";;;BA)"), "{text}");
    assert_eq!(entries(&text), 3, "{text}");
}

#[test]
fn writes_a_file_that_only_administrators_may_read() {
    let folder = TempFolder::new("private");
    let file = folder.0.join("secret.txt");

    write_file(&file, b"secret", Readers::Administrators).unwrap();

    let text = sddl(&file);
    assert!(text.starts_with("D:P"), "{text}");
    assert!(!text.contains(";;;IU)"), "{text}");
    assert_eq!(entries(&text), 2, "{text}");
}

/// Makes `link` a junction to `target`. Works without administrator rights.
fn make_junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(link)
        .arg(target)
        .output()
        .expect("cmd runs");
    assert!(status.status.success(), "mklink failed");
}

#[test]
fn replaces_a_junction_without_touching_what_it_points_at() {
    let parent = TempFolder::new("junction");
    let target = parent.0.join("elsewhere");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("keep.txt"), b"keep").unwrap();
    let before = sddl(&target);
    let folder = parent.0.join("data");
    make_junction(&folder, &target);

    create_private_folder(&folder).unwrap();

    // The junction is gone and a real, locked folder stands in its place ...
    let text = sddl(&folder);
    assert!(text.starts_with("D:P"), "{text}");
    assert_eq!(entries(&text), 2, "{text}");
    let attributes = std::fs::symlink_metadata(&folder)
        .unwrap()
        .file_attributes();
    assert_eq!(attributes & REPARSE_POINT, 0, "still a link");
    // ... and the place it pointed at is exactly as it was.
    assert_eq!(std::fs::read(target.join("keep.txt")).unwrap(), b"keep");
    assert_eq!(sddl(&target), before);
}

#[test]
fn refuses_a_file_in_the_way_and_leaves_it_alone() {
    let parent = TempFolder::new("in-the-way");
    let folder = parent.0.join("data");
    std::fs::write(&folder, b"not a folder").unwrap();

    assert!(matches!(
        create_private_folder(&folder),
        Err(FileError::Unsafe)
    ));
    assert_eq!(std::fs::read(&folder).unwrap(), b"not a folder");
}

/// What the installer does to the install folder (`apps/desktop/windows/hooks.nsh`; keep the two
/// in step): the administrators own it, only the system and administrators may change it, users
/// may read and run, and what is already inside gets the same. Answers the permissions after
/// each step, for the message of a test that fails.
fn close_like_the_installer(folder: &Path) -> String {
    let mut log = vec![format!("start: {}", sddl(folder))];
    let mut run = |arguments: &[&str]| {
        let output = Command::new("icacls").args(arguments).output().unwrap();
        assert!(output.status.success(), "icacls {arguments:?} failed");
        log.push(format!("{}: {}", arguments[1], sddl(folder)));
    };
    let folder_text = folder.to_str().unwrap();
    run(&[folder_text, "/setowner", "*S-1-5-32-544", "/T", "/C", "/L"]);
    // Drops the entries of its own that the folder got when it was made.
    run(&[folder_text, "/reset"]);
    run(&[
        folder_text,
        "/inheritance:r",
        "/grant:r",
        "*S-1-5-18:(OI)(CI)F",
        "*S-1-5-32-544:(OI)(CI)F",
        "*S-1-5-32-545:(OI)(CI)RX",
    ]);
    run(&[&format!("{folder_text}\\*"), "/reset", "/T", "/C", "/L"]);
    log.join("\n")
}

fn put_a_program_in(folder: &Path) -> PathBuf {
    let program = folder.join("spiderred-service.exe");
    std::fs::write(&program, b"program").unwrap();
    program
}

#[test]
fn accepts_an_install_folder_closed_like_the_installer_closes_it() {
    let folder = TempFolder::new("install-closed");
    let program = put_a_program_in(&folder.0);
    let log = close_like_the_installer(&folder.0);

    if let Err(error) = check_install_is_locked(&program) {
        panic!("{error:?}\n{log}\nfile: {}", sddl(&program));
    }
}

#[test]
fn accepts_an_install_folder_that_got_an_entry_of_its_own_for_the_account_that_made_it() {
    let folder = TempFolder::new("install-creator");
    let program = put_a_program_in(&folder.0);
    // A folder made where nothing is passed on gets the default permissions of the account
    // that made it, as an entry of its own. Inheritance cannot remove such an entry.
    let user = std::env::var("USERNAME").unwrap();
    let granted = Command::new("icacls")
        .arg(&folder.0)
        .args(["/inheritance:r", "/grant:r"])
        .arg(format!("{user}:(OI)(CI)F"))
        .output()
        .unwrap();
    assert!(granted.status.success());
    let log = close_like_the_installer(&folder.0);

    if let Err(error) = check_install_is_locked(&program) {
        panic!("{error:?}\n{log}\nfile: {}", sddl(&program));
    }
}

#[test]
fn refuses_an_install_folder_that_any_user_can_change() {
    let folder = TempFolder::new("install-open");
    let program = put_a_program_in(&folder.0);
    // The folder inherits what the temporary folder gives: this user may change it.
    let Err(FileError::NotLocked { who, .. }) = check_install_is_locked(&program) else {
        panic!("an open folder was accepted");
    };
    assert!(!who.is_empty());

    // The same folder with "Authenticated Users: Modify", as a folder on a data drive gets it.
    close_like_the_installer(&folder.0);
    let status = Command::new("icacls")
        .arg(&folder.0)
        .args(["/grant", "*S-1-5-11:(OI)(CI)M"])
        .output()
        .unwrap();
    assert!(status.status.success());
    assert!(matches!(
        check_install_is_locked(&program),
        Err(FileError::NotLocked { .. })
    ));
}

#[test]
fn refuses_a_program_file_that_a_user_can_change_in_a_closed_folder() {
    let folder = TempFolder::new("install-file");
    let program = put_a_program_in(&folder.0);
    close_like_the_installer(&folder.0);
    let status = Command::new("icacls")
        .arg(&program)
        .args(["/grant", "*S-1-5-32-545:(M)"])
        .output()
        .unwrap();
    assert!(status.status.success());

    assert!(matches!(
        check_install_is_locked(&program),
        Err(FileError::NotLocked { .. })
    ));
}
