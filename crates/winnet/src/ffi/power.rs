//! What the power settings say about this PC (ADR-027): whether it has a battery and how soon
//! it goes to sleep by itself.

use std::ptr;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, PowerGetActiveScheme, PowerReadACValueIndex, SYSTEM_POWER_STATUS,
};
use windows::core::GUID;

/// `BatteryFlag` bit: the PC has no battery.
const NO_BATTERY: u8 = 128;
/// `BatteryFlag` value: the status is not known.
const UNKNOWN_BATTERY: u8 = 255;

/// The "Sleep" settings group.
const SLEEP_SUBGROUP: GUID = GUID::from_u128(0x238c9fa8_0aad_41ed_83f4_97be242c8f20);
/// "Sleep after".
const SLEEP_AFTER: GUID = GUID::from_u128(0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da);

/// Whether this PC runs on a battery. `None` when Windows cannot say.
pub(crate) fn has_battery() -> Option<bool> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid, writable `SYSTEM_POWER_STATUS`.
    unsafe { GetSystemPowerStatus(&raw mut status) }.ok()?;
    match status.BatteryFlag {
        UNKNOWN_BATTERY => None,
        flag => Some(flag & NO_BATTERY == 0),
    }
}

/// How long the PC may sit idle on mains power before it sleeps, as the active power plan says.
/// `Some(Duration::ZERO)` means never. `None` when it cannot be read.
pub(crate) fn sleep_after_on_mains() -> Option<Duration> {
    let mut scheme: *mut GUID = ptr::null_mut();
    // SAFETY: `scheme` is a valid place for a pointer. On success Windows fills it with a
    // buffer that has to be released with `LocalFree`, which is done below.
    let status = unsafe { PowerGetActiveScheme(None, &raw mut scheme) };
    if status != ERROR_SUCCESS || scheme.is_null() {
        return None;
    }
    let mut seconds = 0u32;
    let (subgroup, setting) = (SLEEP_SUBGROUP, SLEEP_AFTER);
    // SAFETY: `scheme` points at the GUID Windows just wrote; the two GUIDs and `seconds` are
    // live locals, valid for the whole call.
    let read = unsafe {
        PowerReadACValueIndex(
            None,
            Some(scheme.cast_const()),
            Some(&raw const subgroup),
            Some(&raw const setting),
            &raw mut seconds,
        )
    };
    // SAFETY: `scheme` came from `PowerGetActiveScheme`, which says to release it this way, and
    // it is not used afterwards.
    unsafe { LocalFree(Some(HLOCAL(scheme.cast()))) };
    (read == ERROR_SUCCESS).then(|| Duration::from_secs(u64::from(seconds)))
}
