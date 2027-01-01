// SPDX-License-Identifier: GPL-3.0-or-later
#[path = "../rpc/daemon/apps_mem.rs"]
mod apps_mem;
#[allow(dead_code)]
#[path = "../rpc/daemon/service.rs"]
mod service;
#[path = "../rpc/daemon/show.rs"]
mod show;
#[path = "../rpc/daemon/os.rs"]
mod os;
#[path = "../rpc/daemon/registry.rs"]
mod registry;

use hexagonfs::{Access, Fs, OpenMode};
use std::fs;

#[test]
fn private_seed_and_virtual_paths() {
    let tmp = std::env::temp_dir().join(format!("ssc-test-{}", std::process::id()));
    fs::create_dir(&tmp).unwrap();
    let vendor = tmp.join("vendor");
    let data = tmp.join("data");
    let seed = vendor.join("seed");
    fs::create_dir_all(seed.join("registry")).unwrap();
    fs::create_dir(&data).unwrap();
    fs::create_dir(vendor.join("config")).unwrap();
    fs::write(vendor.join("config/mock.json"), b"mock").unwrap();
    fs::write(seed.join("sns_reg_version"), b"mock").unwrap();
    assert!(registry::seed(&seed, &data).is_err());
    assert!(!data.join("registry").exists());
    fs::write(seed.join("registry/mock"), b"mock").unwrap();
    registry::seed(&seed, &data).unwrap();

    let (tree, root) = registry::served_tree(&vendor, &data).unwrap();
    let mut vfs = Fs::new(os::RealOs, tree, root);
    let root = vfs.open_root().unwrap();
    let search = vfs.open_at(root, b"/usr/lib/qcom/adsp/").unwrap();
    vfs.open_at(root, b"/vendor/etc/acdbdata/").unwrap();
    vfs.open_at(search, b"/odm/etc/sensor/config/mock.json").unwrap();
    vfs.open_at(search, b"/vendor/etc/sensors/config/mock.json").unwrap();
    vfs.open_at(search, b"/persist/sensors/registry/registry/mock").unwrap();
    let mode = OpenMode {
        access: Access::Write, create: true, truncate: true, append: false, exclusive: false,
    };
    assert!(vfs.create(root, b"/odm/etc/sensor/config/other", mode).is_err());
    let temp = b"/mnt/vendor/persist/sensors/registry/registry/../temp.json";
    let fd = vfs.create(search, temp, mode).unwrap();
    vfs.write(fd, b"updated").unwrap();
    vfs.close(fd).unwrap();
    vfs.rename(root, temp, b"/persist/sensors/registry/registry/mock").unwrap();
    registry::seed(&seed, &data).unwrap();
    assert_eq!(fs::read(data.join("registry/registry/mock")).unwrap(), b"updated");
    assert_eq!(fs::read(seed.join("registry/mock")).unwrap(), b"mock");
    let version = data.join("registry/sns_reg_version");
    fs::remove_file(&version).unwrap();
    registry::seed(&seed, &data).unwrap();
    assert!(!data.join(".seed").exists());
    assert_eq!(fs::read(version).unwrap(), b"mock");
    assert_eq!(fs::read(data.join("registry/registry/mock")).unwrap(), b"updated");
    fs::remove_dir_all(tmp).unwrap();
}

#[test]
fn session_map_limit() {
    use apps_mem::{AppsMem, Mapper, MAX_MAP, REQUEST_MAP64};
    use hexagonrpc_wire::{InBufs, OutBufs, Span, aee};
    use service::Service;

    struct Fake;
    impl Mapper for Fake {
        fn map(&mut self, _: u32, _: u64) -> std::io::Result<u64> {
            Ok(42)
        }
    }
    let mut mem = AppsMem::new(Fake);
    let mut request = |len: u64| {
        let mut input = [0u8; 32];
        input[8..12].copy_from_slice(&0x1000u32.to_le_bytes());
        input[24..].copy_from_slice(&len.to_le_bytes());
        mem.call(
            REQUEST_MAP64,
            &InBufs::new(&input, &[Span { off: 0, len: 32 }]),
            &mut OutBufs::new(&mut [0; 16], &[Span { off: 0, len: 16 }]),
        )
    };
    assert_eq!(request(0), Err(aee::EBADPARM));
    assert_eq!(request(u64::MAX), Err(aee::EBADPARM));
    for _ in 0..4 {
        request(MAX_MAP - 1).unwrap();
    }
    assert_eq!(request(1), Err(aee::ENOMEMORY));
}
