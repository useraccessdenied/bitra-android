// SPDX-License-Identifier: GPL-3.0-or-later
//! Android entry point for the bitra sensors protection domain.

use hexagonfs::Fs;
use hexagonrpc_sys::fastrpc;
use std::fs::OpenOptions;
use std::io;
use std::os::fd::AsFd;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

mod apps_mem;
mod apps_std;
mod device;
mod listener;
mod os;
mod registry;
mod service;
mod show;

fn serve() -> Result<(), String> {
    let vendor = Path::new("/vendor/etc/bitra-ssc");
    let data = Path::new("/data/vendor/bitra-ssc");
    registry::seed(&vendor.join("seed"), data).map_err(|e| format!("registry seed failed: {e}"))?;
    let (tree, root) = registry::served_tree(vendor, data).map_err(|e| e.to_string())?;
    let mut files = apps_std::AppsStd::new(Fs::new(os::RealOs, tree, root))
        .map_err(|e| format!("file service: {e}"))?;
    let fd = loop {
        match OpenOptions::new().read(true).write(true).open("/dev/fastrpc-sdsp") {
            Ok(fd) => break fd,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(format!("open SDSP: {e}")),
        }
    };
    fastrpc::init_attach_sns(fd.as_fd()).map_err(|e| format!("INIT_ATTACH_SNS: {e}"))?;
    let mut device = device::Device::new(fd.as_fd());
    device::register_listener(&mut device)?;
    let mut memory = apps_mem::AppsMem::new(device);
    let mut services = service::Interfaces::new(vec![&mut files, &mut memory]);
    log::info!("SDSP sensors listener registered");
    let reason = listener::Listener::new().run(&mut device, &mut services);
    Err(format!("SDSP listener ended: {reason:?}"))
}

fn main() -> ExitCode {
    logger::init(logger::Config::default().with_tag_on_device("BitraRPC"));
    if let Err(reason) = serve() {
        log::error!("{reason}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
