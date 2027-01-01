// SPDX-License-Identifier: GPL-3.0-or-later
//! Signals to child processes.

use std::io;

use crate::ffi;

/// Ask process `pid` to terminate (`SIGTERM`).
pub fn terminate(pid: u32) -> io::Result<()> {
    let pid = i32::try_from(pid).map_err(|_| io::Error::from_raw_os_error(3))?;
    // A pid of 0 or below would signal a process group: never do that.
    if pid <= 0 {
        return Err(io::Error::from_raw_os_error(3));
    }
    // SAFETY: kill() has no memory-safety preconditions.
    if unsafe { ffi::kill(pid, ffi::SIGTERM) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
