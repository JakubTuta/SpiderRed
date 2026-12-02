//! File and folder permissions, set from a security descriptor string (SDDL).

use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT,
    SetNamedSecurityInfoW,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
};
use windows::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_NONE,
};
use windows::core::{BOOL, PCWSTR};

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
