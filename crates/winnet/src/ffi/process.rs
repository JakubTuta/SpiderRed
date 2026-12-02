//! Process names and program files via `OpenProcess` and `QueryFullProcessImageNameW`.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;

use spiderred_core::net_source::ProcessLabel;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

/// Process id of the Windows kernel ("System").
const SYSTEM_PID: u32 = 4;
/// Room for a long path, in UTF-16 units.
const PATH_CAPACITY: usize = 4096;

/// Finds the program name for a process id, and the path of its file when Windows tells.
/// Never fails: unknown cases get a label.
pub(crate) fn lookup(pid: u32) -> (ProcessLabel, Option<String>) {
    if pid == SYSTEM_PID {
        return (ProcessLabel::System, None);
    }

    // SAFETY: `OpenProcess` has no memory-safety preconditions; it returns a handle or error.
    let opened = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) };
    let raw = match opened {
        Ok(handle) => handle,
        Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => {
            return (ProcessLabel::Protected, None);
        }
        Err(_) => return (ProcessLabel::Unknown, None),
    };
    // SAFETY: `raw` was just returned by `OpenProcess`, nothing else owns it, and the
    // `OwnedHandle` closes it exactly once on drop.
    let owned = unsafe { OwnedHandle::from_raw_handle(raw.0) };

    let mut buffer = vec![0u16; PATH_CAPACITY];
    let mut length = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    // SAFETY: the handle is valid for the call; `buffer` is writable for `length` UTF-16
    // units; `length` is a valid in/out pointer.
    let result = unsafe {
        QueryFullProcessImageNameW(
            HANDLE(owned.as_raw_handle()),
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut length,
        )
    };
    if result.is_err() {
        return (ProcessLabel::Unknown, None);
    }
    let length = usize::try_from(length).unwrap_or(0).min(buffer.len());
    let path = String::from_utf16_lossy(&buffer[..length]);
    match name_from_path(&path) {
        Some(name) => (ProcessLabel::Named(name), Some(path)),
        None => (ProcessLabel::Unknown, None),
    }
}

/// `C:\Program Files\App\app.exe` becomes `app`.
fn name_from_path(path: &str) -> Option<String> {
    let stem = Path::new(path).file_stem()?.to_str()?;
    (!stem.is_empty()).then(|| stem.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_directory_and_extension() {
        assert_eq!(
            name_from_path(r"C:\Program Files\Mozilla Firefox\firefox.exe").as_deref(),
            Some("firefox")
        );
        assert_eq!(name_from_path(""), None);
    }

    #[test]
    fn labels_the_kernel_as_system() {
        assert_eq!(lookup(SYSTEM_PID), (ProcessLabel::System, None));
    }

    #[test]
    fn names_the_current_process_and_finds_its_file() {
        let (label, path) = lookup(std::process::id());
        assert!(matches!(label, ProcessLabel::Named(_)), "{label:?}");
        assert!(path.is_some_and(|path| path.to_lowercase().ends_with(".exe")));
    }
}
