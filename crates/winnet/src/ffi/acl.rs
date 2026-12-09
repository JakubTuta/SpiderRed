//! File and folder permissions, set from a security descriptor string (SDDL).

use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1,
    SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows::Win32::Security::{
    ACL, CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid, GetSecurityDescriptorDacl,
    GetTokenInformation, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_QUERY,
    TOKEN_USER, TokenUser, WELL_KNOWN_SID_TYPE, WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE,
    FILE_SHARE_NONE,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{BOOL, PCWSTR, PWSTR};

use crate::files::FileError;

/// A security descriptor made from an SDDL string. Freed on drop.
struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

impl SecurityDescriptor {
    fn from_sddl(sddl: &str) -> Result<Self, FileError> {
        let wide = wide_nul(sddl.as_ref());
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call;
        // `descriptor` is a valid out pointer. On success the system allocates the descriptor
        // and `Drop` frees it with `LocalFree`.
        let converted = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(wide.as_ptr()),
                SDDL_REVISION_1,
                &raw mut descriptor,
                None,
            )
        };
        converted.map_err(|error| {
            os(
                "ConvertStringSecurityDescriptorToSecurityDescriptorW",
                &error,
            )
        })?;
        Ok(Self(descriptor))
    }
}

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: the descriptor was allocated by the system with `LocalAlloc` semantics and
        // is freed exactly once, here. Nothing points into it after this struct is gone.
        unsafe {
            LocalFree(Some(HLOCAL(self.0.0)));
        }
    }
}

/// Replaces the permissions of an existing file or folder with those in `sddl`, and stops it
/// from inheriting permissions from its parent. Entries marked to be inherited are passed on
/// to what is inside a folder.
pub(crate) fn protect(path: &Path, sddl: &str) -> Result<(), FileError> {
    let descriptor = SecurityDescriptor::from_sddl(sddl)?;
    let mut present = BOOL::default();
    let mut defaulted = BOOL::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    // SAFETY: `descriptor.0` is a valid descriptor; the three out pointers are valid. The
    // returned ACL points into the descriptor, which stays alive until the end of this function.
    unsafe {
        GetSecurityDescriptorDacl(
            descriptor.0,
            &raw mut present,
            &raw mut dacl,
            &raw mut defaulted,
        )
    }
    .map_err(|error| os("GetSecurityDescriptorDacl", &error))?;
    if !present.as_bool() || dacl.is_null() {
        return Err(FileError::Os {
            operation: "GetSecurityDescriptorDacl",
            code: 0,
        });
    }

    let wide = wide_nul(path.as_os_str());
    // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call; `dacl` points to
    // a valid ACL inside `descriptor`, which is still alive. The owner, group and SACL
    // arguments are `None`, and the flags only ask to change the DACL.
    let status = unsafe {
        SetNamedSecurityInfoW(
            PCWSTR(wide.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(dacl.cast_const()),
            None,
        )
    };
    if status.is_err() {
        return Err(FileError::Os {
            operation: "SetNamedSecurityInfoW",
            code: status.0,
        });
    }
    Ok(())
}

/// Creates a new file that only the permissions in `sddl` can reach, and opens it for writing.
/// Fails if the file exists.
pub(crate) fn create_new(path: &Path, sddl: &str) -> Result<File, FileError> {
    let descriptor = SecurityDescriptor::from_sddl(sddl)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
        lpSecurityDescriptor: descriptor.0.0,
        bInheritHandle: BOOL(0),
    };
    let wide = wide_nul(path.as_os_str());
    // SAFETY: `wide` is a NUL-terminated UTF-16 path; `attributes` points to a valid
    // descriptor that outlives the call; no template file is used.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            Some(&raw const attributes),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(|error| os("CreateFileW", &error))?;
    // SAFETY: `handle` was just returned by `CreateFileW`; nothing else owns it, and the
    // `File` closes it exactly once.
    let owned = unsafe { OwnedHandle::from_raw_handle(handle.0) };
    Ok(File::from(owned))
}

/// Creates a new folder that only the permissions in `sddl` can reach. The permissions are part
/// of the creation, so nobody can slip in between "created" and "locked".
///
/// Returns `false`, and changes nothing, when something of that name already exists.
pub(crate) fn create_new_folder(path: &Path, sddl: &str) -> Result<bool, FileError> {
    let descriptor = SecurityDescriptor::from_sddl(sddl)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
        lpSecurityDescriptor: descriptor.0.0,
        bInheritHandle: BOOL(0),
    };
    let wide = wide_nul(path.as_os_str());
    // SAFETY: `wide` is a NUL-terminated UTF-16 path; `attributes` points to a valid
    // descriptor that outlives the call.
    let created = unsafe { CreateDirectoryW(PCWSTR(wide.as_ptr()), Some(&raw const attributes)) };
    match created {
        Ok(()) => Ok(true),
        Err(error) if error.code() == ERROR_ALREADY_EXISTS.to_hresult() => Ok(false),
        Err(error) => Err(os("CreateDirectoryW", &error)),
    }
}

/// Who may do what with `path`, as SDDL text such as `D:PAI(A;;FA;;;SY)(A;;FA;;;BA)`. Only the
/// discretionary access list is asked for. Aliases and rights are in the system's own words, so
/// the text does not depend on the language of Windows.
///
/// This follows a link to what it points at, so ask about links first.
pub(crate) fn dacl_sddl(path: &Path) -> Result<String, FileError> {
    let wide = wide_nul(path.as_os_str());
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call; `descriptor` is a
    // valid out pointer and the other out pointers are not asked for. On success the system
    // allocates `descriptor`.
    let status = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(wide.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            &raw mut descriptor,
        )
    };
    if status.is_err() {
        return Err(FileError::Os {
            operation: "GetNamedSecurityInfoW",
            code: status.0,
        });
    }
    let descriptor = SecurityDescriptor(descriptor);

    let mut text = PWSTR::null();
    // SAFETY: `descriptor.0` is a valid descriptor; `text` is a valid out pointer. On success the
    // system allocates the string, which is freed below with `LocalFree`.
    unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor.0,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &raw mut text,
            None,
        )
    }
    .map_err(|error| {
        os(
            "ConvertSecurityDescriptorToStringSecurityDescriptorW",
            &error,
        )
    })?;
    // SAFETY: on success `text` points to a NUL-terminated UTF-16 string that nothing else frees.
    let result = unsafe { text.to_string() };
    // SAFETY: `text` was allocated by the system with `LocalAlloc` semantics and is freed exactly
    // once, here. `result` is a copy.
    unsafe {
        LocalFree(Some(HLOCAL(text.0.cast())));
    }
    result.map_err(|_| FileError::Os {
        operation: "ConvertSecurityDescriptorToStringSecurityDescriptorW",
        code: 0,
    })
}

/// Whether the owner of `path` is the system, the administrators group, or the account this
/// program runs as. Whoever owns a folder can change who may use it, so only these owners are
/// trusted with data that the service later reads and writes.
///
/// This follows a link to what it points at, so ask about links first.
pub(crate) fn owner_is_trusted(path: &Path) -> Result<bool, FileError> {
    let wide = wide_nul(path.as_os_str());
    let mut owner = PSID::default();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call; `owner` and
    // `descriptor` are valid out pointers and the other out pointers are not asked for. On
    // success the system allocates `descriptor` and `owner` points into it.
    let status = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(wide.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            None,
            None,
            &raw mut descriptor,
        )
    };
    if status.is_err() {
        return Err(FileError::Os {
            operation: "GetNamedSecurityInfoW",
            code: status.0,
        });
    }
    // `owner` lives inside this descriptor, which is freed when this function ends.
    let _descriptor = SecurityDescriptor(descriptor);
    Ok(is_well_known(owner, WinLocalSystemSid)?
        || is_well_known(owner, WinBuiltinAdministratorsSid)?
        || is_current_user(owner)?)
}

/// Whether `sid` is the well-known account `kind`.
fn is_well_known(sid: PSID, kind: WELL_KNOWN_SID_TYPE) -> Result<bool, FileError> {
    // A security identifier is at most `SECURITY_MAX_SID_SIZE` bytes. Four-byte units keep
    // the buffer aligned the way the system expects.
    let mut buffer = [0_u32; (SECURITY_MAX_SID_SIZE as usize).div_ceil(4)];
    let mut size = SECURITY_MAX_SID_SIZE;
    let known = PSID(buffer.as_mut_ptr().cast());
    // SAFETY: `known` points to a buffer of at least `size` bytes; `size` is a valid in/out
    // pointer; no domain is needed for these two accounts.
    unsafe { CreateWellKnownSid(kind, None, Some(known), &raw mut size) }
        .map_err(|error| os("CreateWellKnownSid", &error))?;
    // SAFETY: both are valid security identifiers, and `buffer` is alive for the call.
    Ok(unsafe { EqualSid(sid, known) }.is_ok())
}

/// Whether `sid` is the account this program runs as.
fn is_current_user(sid: PSID) -> Result<bool, FileError> {
    let mut token = HANDLE::default();
    // SAFETY: `GetCurrentProcess` gives a pseudo handle that needs no closing; `token` is a
    // valid out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }
        .map_err(|error| os("OpenProcessToken", &error))?;
    // SAFETY: `token` was just returned by `OpenProcessToken`; nothing else owns it, and the
    // `OwnedHandle` closes it exactly once.
    let token = unsafe { OwnedHandle::from_raw_handle(token.0) };

    // 256 bytes, aligned to 8: room for a `TOKEN_USER` and the largest security identifier.
    let mut buffer = [0_u64; 32];
    let mut needed = 0_u32;
    let length = u32::try_from(size_of_val(&buffer)).unwrap_or(0);
    // SAFETY: the handle is a token opened with `TOKEN_QUERY`; `buffer` is valid for `length`
    // bytes; `needed` is a valid out pointer.
    unsafe {
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            length,
            &raw mut needed,
        )
    }
    .map_err(|error| os("GetTokenInformation", &error))?;
    // SAFETY: on success the buffer starts with a `TOKEN_USER` (8-byte aligned), and the
    // security identifier it points to is stored behind it in the same buffer.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    // SAFETY: both are valid security identifiers, and `buffer` is alive for the call.
    Ok(unsafe { EqualSid(sid, user.User.Sid) }.is_ok())
}

fn wide_nul(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

fn os(operation: &'static str, error: &windows::core::Error) -> FileError {
    // The HRESULT of a Win32 error keeps the error number in its low 16 bits.
    FileError::Os {
        operation,
        code: u32::try_from(error.code().0 & 0xFFFF).unwrap_or(0),
    }
}
