// SPDX-License-Identifier: GPL-3.0-or-later
//! Result codes of remote procedures (the `AEE_*` numbers of the Qualcomm SDK).

pub const SUCCESS: u32 = 0;
pub const EFAILED: u32 = 1;
pub const ENOMEMORY: u32 = 2;
pub const EBADPARM: u32 = 14;
pub const EUNSUPPORTED: u32 = 20;
pub const EINTERRUPTED: u32 = 46;

/// Descriptions of the codes 0..=49, as libhexagonrpc prints them.
const MESSAGES: [&str; 50] = [
    "No error",
    "General failure",
    "Insufficient RAM",
    "Specified class unsupported",
    "Version not supported",
    "Object already loaded",
    "Unable to load object/applet",
    "Unable to unload object/applet",
    "Alarm is pending",
    "Invalid time",
    "NULL class object",
    "Invalid metric specified",
    "App/Component Expired",
    "Invalid state",
    "Invalid parameter",
    "Invalid URL scheme",
    "Invalid item",
    "Invalid format",
    "Incomplete item",
    "Insufficient flash",
    "API is not supported",
    "Privileges are insufficient for this operation",
    "Unable to find specified resource",
    "Non re-entrant API re-entered",
    "API called in wrong task context",
    "App/Module left memory allocated when released.",
    "Operation is already in progress",
    "ADS mutual authorization failed",
    "Need service programming",
    "bad memory pointer",
    "heap corruption",
    "Context (system, interface, etc.) is idle",
    "Context (system, interface, etc.) is busy",
    "Invalid subscriber ID",
    "No type detected/found",
    "Need more data/info",
    "ADS Capabilities do not match those required for phone",
    "App failed to close properly",
    "Destination buffer given is too small",
    "No such name, port, socket or service exists or is valid",
    "ACK pending on application",
    "Not an owner authorized to perform the operation",
    "Current item is invalid",
    "Not allowed to perform the operation",
    "Invalid handle",
    "Out of handles",
    "Waitable call is interrupted",
    "No more items available -- reached end",
    "A CPU exception occurred",
    "Cannot change read-only object or parameter",
];

/// Describe a result code of the remote processor.
pub fn describe(code: u32) -> &'static str {
    usize::try_from(code)
        .ok()
        .and_then(|i| MESSAGES.get(i))
        .copied()
        .unwrap_or("Unknown error")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_and_unknown_codes() {
        assert_eq!(describe(EBADPARM), "Invalid parameter");
        assert_eq!(describe(49), "Cannot change read-only object or parameter");
        assert_eq!(describe(50), "Unknown error");
        assert_eq!(describe(u32::MAX), "Unknown error");
    }
}
