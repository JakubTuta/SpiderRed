//! The Windows Filtering Platform: blocks on programs (ADR-031).
//!
//! A block is four filters, one for each of the places Windows asks "may this program talk?":
//! when it connects out and when it accepts a connection, each for IPv4 and for IPv6. Every
//! filter names the program by its file (the "application id" Windows makes of a path) and
//! lets traffic that stays on this PC through. The filters are added to a **dynamic session**:
//! Windows removes everything the session added when the session ends, whatever ended it, so a
//! stopped, killed or crashed service never leaves a block behind.

use spiderred_core::net_source::NetSourceError;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, HANDLE};
use windows::Win32::NetworkManagement::WindowsFilteringPlatform::{
    FWP_ACTION_BLOCK, FWP_BYTE_BLOB, FWP_BYTE_BLOB_TYPE, FWP_CONDITION_FLAG_IS_LOOPBACK,
    FWP_CONDITION_VALUE0, FWP_CONDITION_VALUE0_0, FWP_MATCH_EQUAL, FWP_MATCH_FLAGS_NONE_SET,
    FWP_UINT32, FWPM_ACTION0, FWPM_CONDITION_ALE_APP_ID, FWPM_CONDITION_FLAGS, FWPM_DISPLAY_DATA0,
    FWPM_FILTER_CONDITION0, FWPM_FILTER0, FWPM_LAYER_ALE_AUTH_CONNECT_V4,
    FWPM_LAYER_ALE_AUTH_CONNECT_V6, FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4,
    FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6, FWPM_PROVIDER0, FWPM_SESSION_FLAG_DYNAMIC, FWPM_SESSION0,
    FWPM_SUBLAYER0, FwpmEngineClose0, FwpmEngineOpen0, FwpmFilterAdd0, FwpmFilterDeleteById0,
    FwpmFreeMemory0, FwpmGetAppIdFromFileName0, FwpmProviderAdd0, FwpmSubLayerAdd0,
    FwpmTransactionAbort0, FwpmTransactionBegin0, FwpmTransactionCommit0,
};
use windows::Win32::System::Rpc::RPC_C_AUTHN_WINNT;
use windows::core::{GUID, PCWSTR, PWSTR};

use super::os_error;
use crate::blocks::{Added, Engine};

/// Marks everything SpiderRed adds, so it is easy to find in `netsh wfp show filters`.
const PROVIDER_KEY: GUID = GUID::from_u128(0x7d1f_3b52_2c8e_4a6b_9f41_5e0b_6c2a_8d13);

/// The group the filters sit in. A block in any group ends the decision, so the weight only
/// says who is asked first.
const SUBLAYER_KEY: GUID = GUID::from_u128(0x3a9c_4e17_b5d2_4f08_8c63_1d7e_92b4_a0f5);

const NAME: &str = "SpiderRed";
const FILTER_NAME: &str = "SpiderRed program block";
const DESCRIPTION: &str =
    "Stops a program that a SpiderRed rule names. Windows removes it when SpiderRed stops.";

/// The four places a program is asked about: out and in, IPv4 and IPv6.
const LAYERS: [GUID; 4] = [
    FWPM_LAYER_ALE_AUTH_CONNECT_V4,
    FWPM_LAYER_ALE_AUTH_CONNECT_V6,
    FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4,
    FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6,
];

/// A session with the filtering platform, and the transaction in it when there is one.
pub(crate) struct WfpEngine {
    handle: HANDLE,
    in_transaction: bool,
}

// SAFETY: the handle is a plain RPC handle to the filtering engine that any thread may use, as
// long as calls do not overlap. The only owner is a `Mutex` in `WinNetSource`, which makes sure
// of that.
unsafe impl Send for WfpEngine {}

impl Drop for WfpEngine {
    fn drop(&mut self) {
        self.abort();
        // SAFETY: `handle` came from `FwpmEngineOpen0` and is closed exactly once, here. Closing
        // the session of a dynamic engine removes every object it added.
        let code = unsafe { FwpmEngineClose0(self.handle) };
        if code != 0 {
            tracing::debug!(code, "could not close the filtering session");
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn check(operation: &'static str, code: u32) -> Result<(), NetSourceError> {
    if code == 0 {
        Ok(())
    } else {
        Err(os_error(operation, code))
    }
}

impl Engine for WfpEngine {
    fn open() -> Result<Self, NetSourceError> {
        let mut name = wide(NAME);
        let mut description = wide(DESCRIPTION);
        let session = FWPM_SESSION0 {
            displayData: FWPM_DISPLAY_DATA0 {
                name: PWSTR(name.as_mut_ptr()),
                description: PWSTR(description.as_mut_ptr()),
            },
            flags: FWPM_SESSION_FLAG_DYNAMIC,
            ..Default::default()
        };
        let mut handle = HANDLE::default();
        // SAFETY: `session` and the two buffers its names point to outlive the call; `handle` is
        // a valid out pointer; no server name or credentials are passed (this PC, this account).
        let code = unsafe {
            FwpmEngineOpen0(
                PCWSTR::null(),
                RPC_C_AUTHN_WINNT,
                None,
                Some(&raw const session),
                &raw mut handle,
            )
        };
        check("FwpmEngineOpen0", code)?;
        // From here on `Drop` closes the session, also when something below fails.
        let engine = Self {
            handle,
            in_transaction: false,
        };
        engine.add_provider_and_sublayer()?;
        Ok(engine)
    }

    fn begin(&mut self) -> Result<(), NetSourceError> {
        // SAFETY: `handle` is an open session.
        let code = unsafe { FwpmTransactionBegin0(self.handle, 0) };
        check("FwpmTransactionBegin0", code)?;
        self.in_transaction = true;
        Ok(())
    }

    fn block(&mut self, path: &str) -> Result<Added, NetSourceError> {
        let file = wide(path);
        let mut blob: *mut FWP_BYTE_BLOB = std::ptr::null_mut();
        // SAFETY: `file` is a NUL-terminated wide string that outlives the call; `blob` is a
        // valid out pointer. On success Windows allocates the blob, which `AppId` frees.
        let code = unsafe { FwpmGetAppIdFromFileName0(PCWSTR(file.as_ptr()), &raw mut blob) };
        if code == ERROR_FILE_NOT_FOUND.0 || code == ERROR_PATH_NOT_FOUND.0 {
            return Ok(Added::Missing);
        }
        if code != 0 || blob.is_null() {
            tracing::debug!(code, "Windows could not make an application id of a file");
            return Ok(Added::Unusable);
        }
        let app_id = AppId(blob);
        self.add_filters(&app_id).map(Added::Filters)
    }

    fn unblock(&mut self, filters: &[u64]) -> Result<(), NetSourceError> {
        for id in filters {
            // SAFETY: `handle` is an open session; the id is a plain number.
            let code = unsafe { FwpmFilterDeleteById0(self.handle, *id) };
            // A filter that is gone already is what was wanted.
            if code != 0 && code != FILTER_NOT_FOUND {
                return Err(os_error("FwpmFilterDeleteById0", code));
            }
        }
        Ok(())
    }

    fn commit(&mut self) -> Result<(), NetSourceError> {
        // SAFETY: `handle` is an open session.
        let code = unsafe { FwpmTransactionCommit0(self.handle) };
        check("FwpmTransactionCommit0", code)?;
        self.in_transaction = false;
        Ok(())
    }

    fn abort(&mut self) {
        if !self.in_transaction {
            return;
        }
        self.in_transaction = false;
        // SAFETY: `handle` is an open session with a transaction.
        let code = unsafe { FwpmTransactionAbort0(self.handle) };
        if code != 0 {
            tracing::debug!(code, "could not undo a filtering transaction");
        }
    }
}

/// `FWP_E_FILTER_NOT_FOUND` as the plain error number the filtering functions return.
const FILTER_NOT_FOUND: u32 = 0x8032_0003;

/// The identity of a program file as the filtering platform wants it. Freed on drop.
struct AppId(*mut FWP_BYTE_BLOB);

impl Drop for AppId {
    fn drop(&mut self) {
        let mut memory = self.0.cast::<core::ffi::c_void>();
        // SAFETY: the blob was allocated by `FwpmGetAppIdFromFileName0`, which says it is to be
        // freed with `FwpmFreeMemory0`, once.
        unsafe { FwpmFreeMemory0(&raw mut memory) };
    }
}

impl WfpEngine {
    /// Adds the provider and the group that every filter of SpiderRed belongs to.
    fn add_provider_and_sublayer(&self) -> Result<(), NetSourceError> {
        let mut name = wide(NAME);
        let mut description = wide(DESCRIPTION);
        let display = FWPM_DISPLAY_DATA0 {
            name: PWSTR(name.as_mut_ptr()),
            description: PWSTR(description.as_mut_ptr()),
        };
        let provider = FWPM_PROVIDER0 {
            providerKey: PROVIDER_KEY,
            displayData: display,
            ..Default::default()
        };
        // SAFETY: `provider` and the buffers of its names outlive the call. The session is
        // dynamic, so the provider goes away with it.
        let code = unsafe { FwpmProviderAdd0(self.handle, &raw const provider, None) };
        check("FwpmProviderAdd0", code)?;

        let mut provider_key = PROVIDER_KEY;
        let sublayer = FWPM_SUBLAYER0 {
            subLayerKey: SUBLAYER_KEY,
            displayData: display,
            providerKey: &raw mut provider_key,
            weight: u16::MAX,
            ..Default::default()
        };
        // SAFETY: as above; `provider_key` outlives the call.
        let code = unsafe { FwpmSubLayerAdd0(self.handle, &raw const sublayer, None) };
        check("FwpmSubLayerAdd0", code)
    }

    /// Adds the four filters that stop the program with this application id.
    fn add_filters(&self, app_id: &AppId) -> Result<Vec<u64>, NetSourceError> {
        let mut name = wide(FILTER_NAME);
        let mut description = wide(DESCRIPTION);
        let mut ids = Vec::with_capacity(LAYERS.len());
        for layer in LAYERS {
            let mut conditions = [
                // The program.
                FWPM_FILTER_CONDITION0 {
                    fieldKey: FWPM_CONDITION_ALE_APP_ID,
                    matchType: FWP_MATCH_EQUAL,
                    conditionValue: FWP_CONDITION_VALUE0 {
                        r#type: FWP_BYTE_BLOB_TYPE,
                        Anonymous: FWP_CONDITION_VALUE0_0 { byteBlob: app_id.0 },
                    },
                },
                // Not a connection that stays on this PC.
                FWPM_FILTER_CONDITION0 {
                    fieldKey: FWPM_CONDITION_FLAGS,
                    matchType: FWP_MATCH_FLAGS_NONE_SET,
                    conditionValue: FWP_CONDITION_VALUE0 {
                        r#type: FWP_UINT32,
                        Anonymous: FWP_CONDITION_VALUE0_0 {
                            uint32: FWP_CONDITION_FLAG_IS_LOOPBACK,
                        },
                    },
                },
            ];
            let mut provider_key = PROVIDER_KEY;
            let filter = FWPM_FILTER0 {
                displayData: FWPM_DISPLAY_DATA0 {
                    name: PWSTR(name.as_mut_ptr()),
                    description: PWSTR(description.as_mut_ptr()),
                },
                providerKey: &raw mut provider_key,
                layerKey: layer,
                subLayerKey: SUBLAYER_KEY,
                numFilterConditions: 2,
                filterCondition: conditions.as_mut_ptr(),
                action: FWPM_ACTION0 {
                    r#type: FWP_ACTION_BLOCK,
                    ..Default::default()
                },
                // The weight stays empty: Windows picks one.
                ..Default::default()
            };
            let mut id = 0_u64;
            // SAFETY: the filter, its conditions, the application id and the buffers of its
            // names all outlive the call; `id` is a valid out pointer. A transaction is open,
            // so a failure further on undoes this filter too.
            let code =
                unsafe { FwpmFilterAdd0(self.handle, &raw const filter, None, Some(&raw mut id)) };
            check("FwpmFilterAdd0", code)?;
            ids.push(id);
        }
        Ok(ids)
    }
}
