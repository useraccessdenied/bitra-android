// SPDX-License-Identifier: GPL-3.0-or-later
use hexagonfs::{EntryId, Tree};
use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn copy_item(source: &Path, dest: &Path) -> io::Result<()> {
    fs::copy(source, dest)?;
    fs::set_permissions(dest, fs::Permissions::from_mode(0o600))
}

// Only publish a complete seed. A daemon restart must preserve DSP updates.
pub fn seed(source: &Path, data: &Path) -> io::Result<()> {
    let live = data.join("registry");
    if live.join("registry").is_dir() && live.join("sns_reg_version").is_file() {
        return Ok(());
    }
    let tmp = data.join(".seed");
    if tmp.try_exists()? {
        fs::remove_dir_all(&tmp)?;
    }
    fs::create_dir(&tmp)?;
    let version = tmp.join("sns_reg_version");
    copy_item(&source.join("sns_reg_version"), &version)?;
    // A live directory may contain DSP calibration even if its marker was lost.
    let publish_version = || {
        fs::rename(&version, live.join("sns_reg_version"))?;
        fs::remove_dir(&tmp)
    };
    if live.join("registry").is_dir() {
        return publish_version();
    }
    let items = tmp.join("registry");
    fs::create_dir(&items)?;
    let mut count = 0;
    for entry in fs::read_dir(source.join("registry"))? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            return Err(io::Error::other("unexpected registry entry"));
        }
        copy_item(&entry.path(), &items.join(entry.file_name()))?;
        count += 1;
    }
    if count == 0 {
        return Err(io::Error::other("empty registry seed"));
    }
    if live.is_dir() {
        fs::rename(items, live.join("registry"))?;
        return publish_version();
    }
    fs::rename(tmp, live)
}

pub fn served_tree(bundle: &Path, data: &Path) -> io::Result<(Tree, EntryId)> {
    fn path(base: &Path, sub: &str) -> io::Result<CString> {
        Ok(CString::new(base.join(sub).as_os_str().as_bytes())?)
    }
    let mut t = Tree::new();
    let cfg = t.map("config", path(bundle, "config")?);
    let conf = t.map("sns_reg_config", path(bundle, "sns_reg_config")?);
    let sensors = t.dir("sensors", &[cfg, conf]);
    // apps_std resolves both search handles before every fopen_with_env,
    // even if the file name is absolute. Neither exposes real DSP libraries.
    let acdb = t.dir("acdbdata", &[]);
    let adsp = t.dir("adsp", &[]);
    let qcom = t.dir("qcom", &[adsp]);
    let lib = t.dir("lib", &[qcom]);
    let usr = t.dir("usr", &[lib]);
    let etc = t.dir("etc", &[sensors, acdb]);
    let vendor = t.dir("vendor", &[etc]);
    let system = t.dir("system", &[vendor]);
    let sensor = t.dir("sensor", &[cfg]);
    let etc = t.dir("etc", &[sensor]);
    let odm = t.dir("odm", &[etc]);
    let soc = t.map("soc0", path(bundle, "socinfo")?);
    let devices = t.dir("devices", &[soc]);
    let sys = t.dir("sys", &[devices]);
    // Map the parent too. The firmware writes registry/../temp.json.
    let reg = t.map_rw("registry", path(data, "registry")?);
    let sensors = t.dir("sensors", &[reg]);
    let persist = t.dir("persist", &[sensors]);
    let vp = t.dir("vendor", &[persist]);
    let mnt = t.dir("mnt", &[vp]);
    let root = t.dir("/", &[vendor, system, odm, sys, persist, mnt, usr]);
    Ok((t, root))
}
