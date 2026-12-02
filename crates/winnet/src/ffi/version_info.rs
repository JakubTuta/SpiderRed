//! What a program file says about itself: the description and the company in its version
//! information (ADR-025).
//!
//! The file is not trusted. Everything here is bounded: the block is at most one mebibyte, every
//! pointer Windows hands back is checked against the block before it is read, and each text is at
//! most [`MAX_TEXT_UNITS`] UTF-16 units long.

use std::ffi::c_void;

use windows::Win32::Storage::FileSystem::{
    FILE_VER_GET_NEUTRAL, GetFileVersionInfoExW, GetFileVersionInfoSizeExW, VerQueryValueW,
};
use windows::core::PCWSTR;

use super::aligned_buffer;

/// The biggest version block that is read, in bytes.
const MAX_BLOCK_BYTES: u32 = 1024 * 1024;

/// The longest text that is copied out of a block, in UTF-16 units. Cleaning cuts it shorter.
const MAX_TEXT_UNITS: usize = 512;

/// How many language and code page pairs of a file are tried.
const MAX_TRANSLATIONS: usize = 4;

/// Language and code page pairs to try when the file names none that works: US English with
/// Unicode, US English with Windows Latin 1, and no language with Unicode.
const FALLBACK_TRANSLATIONS: [(u16, u16); 3] =
    [(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0000, 0x04B0)];

/// The text of a file's version information, as written in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawFileInfo {
    /// The `FileDescription` string.
    pub(crate) description: Option<String>,
    /// The `CompanyName` string.
    pub(crate) company: Option<String>,
}

/// Reads the version information of the file at `path`, in its neutral language. `None` when
/// the file has none, cannot be read, or says nothing useful.
pub(crate) fn read(path: &str) -> Option<RawFileInfo> {
    let name = wide(path);
    let mut handle = 0_u32;
    // SAFETY: `name` is NUL-terminated and outlives the call, and `handle` is a valid place for
    // the unused handle value that the function writes.
    let size = unsafe {
        GetFileVersionInfoSizeExW(FILE_VER_GET_NEUTRAL, PCWSTR(name.as_ptr()), &raw mut handle)
    };
    if size == 0 || size > MAX_BLOCK_BYTES {
        return None;
    }

    // Eight-byte aligned, as the version functions expect.
    let mut block = aligned_buffer(size);
    // SAFETY: `name` is NUL-terminated and outlives the call, and `block` is writable for at
    // least `size` bytes, which is the size Windows just asked for.
    let filled = unsafe {
        GetFileVersionInfoExW(
            FILE_VER_GET_NEUTRAL,
            PCWSTR(name.as_ptr()),
            None,
            size,
            block.as_mut_ptr().cast::<c_void>(),
        )
    };
    if filled.is_err() {
        return None;
    }

    let mut tried = Vec::new();
    for (language, code_page) in translations(&block)
        .into_iter()
        .chain(FALLBACK_TRANSLATIONS)
    {
        if tried.contains(&(language, code_page)) {
            continue;
        }
        tried.push((language, code_page));
        let description = string(&block, language, code_page, "FileDescription");
        let company = string(&block, language, code_page, "CompanyName");
        if description.is_some() || company.is_some() {
            return Some(RawFileInfo {
                description,
                company,
            });
        }
    }
    None
}

/// The language and code page pairs that the file lists, at most [`MAX_TRANSLATIONS`].
fn translations(block: &[u64]) -> Vec<(u16, u16)> {
    let Some(bytes) = query(block, "\\VarFileInfo\\Translation", 1) else {
        return Vec::new();
    };
    let (pairs, _) = bytes.as_chunks::<4>();
    pairs
        .iter()
        .take(MAX_TRANSLATIONS)
        .map(|[language_low, language_high, page_low, page_high]| {
            (
                u16::from_le_bytes([*language_low, *language_high]),
                u16::from_le_bytes([*page_low, *page_high]),
            )
        })
        .collect()
}

/// One string of the block for a language and code page. `None` when it is missing or empty.
fn string(block: &[u64], language: u16, code_page: u16, key: &str) -> Option<String> {
    let path = format!("\\StringFileInfo\\{language:04X}{code_page:04X}\\{key}");
    // For a string, Windows reports the length in UTF-16 units, not in bytes.
    let bytes = query(block, &path, 2)?;
    let (pairs, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs
        .iter()
        .take(MAX_TEXT_UNITS)
        .map(|unit| u16::from_le_bytes(*unit))
        .take_while(|unit| *unit != 0)
        .collect();
    let text = String::from_utf16_lossy(&units);
    (!text.trim().is_empty()).then_some(text)
}

/// The bytes of one value of the block. `unit` is how many bytes one unit of the length that
/// Windows reports takes: 1 for binary values, 2 for strings. The range is checked to lie inside
/// the block before it is handed out.
fn query<'a>(block: &'a [u64], sub_block: &str, unit: usize) -> Option<&'a [u8]> {
    let sub_block = wide(sub_block);
    let mut data: *mut c_void = std::ptr::null_mut();
    let mut length = 0_u32;
    // SAFETY: `block` holds a version block that `GetFileVersionInfoExW` filled, `sub_block` is
    // NUL-terminated and outlives the call, and both out pointers are valid places to write to.
    let found = unsafe {
        VerQueryValueW(
            block.as_ptr().cast::<c_void>(),
            PCWSTR(sub_block.as_ptr()),
            &raw mut data,
            &raw mut length,
        )
    };
    if !found.as_bool() || data.is_null() || length == 0 {
        return None;
    }
    let start = block.as_ptr() as usize;
    let end = start.checked_add(block.len().checked_mul(size_of::<u64>())?)?;
    let at = data as usize;
    let bytes = usize::try_from(length).ok()?.checked_mul(unit)?;
    if at < start || at.checked_add(bytes)? > end {
        return None;
    }
    // SAFETY: the range from `at` for `bytes` bytes lies inside `block`, which is borrowed for
    // `'a` and not written to meanwhile, and `u8` has no alignment requirement.
    Some(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), bytes) })
}

/// A NUL-terminated UTF-16 copy of `text`.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows_file(relative: &str) -> String {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
        format!(r"{root}\{relative}")
    }

    #[test]
    fn reads_the_description_of_a_windows_program() {
        let info = read(&windows_file(r"System32\svchost.exe")).expect("svchost has version info");
        // The words depend on the language of Windows, so only check there are some.
        assert!(
            info.description
                .as_deref()
                .is_some_and(|text| !text.is_empty())
        );
        assert!(info.company.as_deref().is_some_and(|text| !text.is_empty()));
    }

    #[test]
    fn reads_nothing_from_a_file_without_version_information() {
        assert_eq!(read(&windows_file("win.ini")), None);
    }

    #[test]
    fn reads_nothing_from_a_missing_file() {
        assert_eq!(read(r"C:\this\folder\does\not\exist.exe"), None);
        assert_eq!(read(""), None);
    }
}
