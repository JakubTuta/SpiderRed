//! The Windows Firewall rules of the DNS sensor (ADR-027), through the `INetFwPolicy2` COM
//! interface.
//!
//! Changing the rules needs administrator rights, which the service has.

use spiderred_core::net_source::NetSourceError;
use windows::Win32::Foundation::VARIANT_TRUE;
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwRule, INetFwRules, NET_FW_ACTION_ALLOW, NET_FW_IP_PROTOCOL_TCP,
    NET_FW_IP_PROTOCOL_UDP, NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE,
    NET_FW_PROFILE2_PUBLIC, NET_FW_RULE_DIR_IN, NetFwPolicy2, NetFwRule,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::BSTR;

use super::os_error;

const UDP_RULE: &str = "SpiderRed name lookups (UDP)";
const TCP_RULE: &str = "SpiderRed name lookups (TCP)";
const DESCRIPTION: &str =
    "Lets devices on the home network send name lookups to SpiderRed while the DNS sensor is on.";
/// The firewall's name for "the addresses of the network this PC is on".
const LOCAL_SUBNET: &str = "LocalSubnet";

/// COM for the length of one call. Declare it first, so it is dropped after the COM objects.
struct ComScope {
    initialized: bool,
}

impl ComScope {
    fn enter() -> Self {
        // SAFETY: plain call with no pointers. Every success, also "already initialized", has to
        // be matched by one `CoUninitialize`, which `drop` does.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            initialized: result.is_ok(),
        }
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: matches the successful `CoInitializeEx` of `enter` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn com_error(operation: &'static str, error: &windows::core::Error) -> NetSourceError {
    os_error(operation, u32::from_ne_bytes(error.code().0.to_ne_bytes()))
}

/// Adds the two rules (`open`) or removes them. Rules that are there are replaced, so there is
/// never a duplicate, and removing rules that are not there is not an error.
pub(crate) fn set_dns_rules(open: bool) -> Result<(), NetSourceError> {
    let _com = ComScope::enter();
    // SAFETY: COM is initialized on this thread by `_com`, and the class id is the firewall's.
    let policy: INetFwPolicy2 =
        unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| com_error("CoCreateInstance(NetFwPolicy2)", &error))?;
    // SAFETY: `policy` is a live COM object.
    let rules =
        unsafe { policy.Rules() }.map_err(|error| com_error("INetFwPolicy2::Rules", &error))?;

    for name in [UDP_RULE, TCP_RULE] {
        // SAFETY: `rules` is a live COM object and the name is a valid BSTR.
        unsafe { rules.Remove(&BSTR::from(name)) }
            .map_err(|error| com_error("INetFwRules::Remove", &error))?;
    }
    if !open {
        return Ok(());
    }

    let program = std::env::current_exe().map_err(|error| NetSourceError::Io {
        operation: "finding this program",
        kind: error.kind(),
    })?;
    for (name, protocol) in [
        (UDP_RULE, NET_FW_IP_PROTOCOL_UDP.0),
        (TCP_RULE, NET_FW_IP_PROTOCOL_TCP.0),
    ] {
        add_rule(&rules, name, protocol, &program.to_string_lossy())
            .map_err(|error| com_error("INetFwRules::Add", &error))?;
    }
    Ok(())
}

/// Adds one allow rule for port 53 of this program, for the local subnet only.
fn add_rule(
    rules: &INetFwRules,
    name: &str,
    protocol: i32,
    program: &str,
) -> windows::core::Result<()> {
    // SAFETY: COM is initialized on the calling thread (`ComScope`), the class id is the rule's,
    // and every text is a valid BSTR that lives for the whole call.
    unsafe {
        let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
        rule.SetName(&BSTR::from(name))?;
        rule.SetDescription(&BSTR::from(DESCRIPTION))?;
        rule.SetApplicationName(&BSTR::from(program))?;
        rule.SetProtocol(protocol)?;
        rule.SetLocalPorts(&BSTR::from("53"))?;
        rule.SetRemoteAddresses(&BSTR::from(LOCAL_SUBNET))?;
        rule.SetDirection(NET_FW_RULE_DIR_IN)?;
        rule.SetAction(NET_FW_ACTION_ALLOW)?;
        rule.SetProfiles(NET_FW_PROFILE2_PRIVATE.0 | NET_FW_PROFILE2_DOMAIN.0)?;
        rule.SetEnabled(VARIANT_TRUE)?;
        rules.Add(&rule)
    }
}

/// Whether the network this PC is on is a public one: the firewall's public profile is active
/// and neither the private nor the domain profile is. `None` when it cannot be read.
pub(crate) fn network_is_public() -> Option<bool> {
    let _com = ComScope::enter();
    // SAFETY: COM is initialized on this thread by `_com`, and the class id is the firewall's.
    let policy: INetFwPolicy2 =
        unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER) }.ok()?;
    // SAFETY: `policy` is a live COM object.
    let active = unsafe { policy.CurrentProfileTypes() }.ok()?;
    let public = active & NET_FW_PROFILE2_PUBLIC.0 != 0;
    let trusted = active & (NET_FW_PROFILE2_PRIVATE.0 | NET_FW_PROFILE2_DOMAIN.0) != 0;
    Some(public && !trusted)
}
