// SPDX-License-Identifier: GPL-3.0-or-later
//! Unit tests of the tree logic on the in-memory operating system. The same
//! scenarios run against the real file system in hexagonrpcd/tests/.

use alloc::ffi::CString;
use alloc::format;

use crate::fs::{MAX_FD, MAX_NODES};
use crate::mem_os::MemOs;
use crate::os::{Access, OpenMode, S_IFDIR, S_IFREG, Whence};
use crate::{Errno, Fs, Tree};

fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

/// `/` with `rw` (writable), `ro`, `empty` (missing), `gone` (missing, plain
/// map) and `sub/ro2` (the same directory as `ro` one level deeper).
fn setup() -> (Fs<MemOs>, u32) {
    let os = MemOs::new();
    os.mkdir_p("/data/rw");
    os.mkdir_p("/data/ro/dir");
    os.put("/data/rw/existing", b"old");
    os.put("/data/ro/fixed", b"do not touch");
    let mut t = Tree::new();
    let rw = t.map_rw("rw", c("/data/rw/"));
    let ro = t.map("ro", c("/data/ro/"));
    let empty = t.map_or_empty("empty", c("/missing/"));
    let gone = t.map("gone", c("/missing/"));
    let ro2 = t.map("ro2", c("/data/ro"));
    let sub = t.dir("sub", &[ro2]);
    let root = t.dir("/", &[rw, ro, empty, gone, sub]);
    let mut fs = Fs::new(os, t, root);
    let rootfd = fs.open_root().unwrap();
    (fs, rootfd)
}

const WRITE_NEW: OpenMode = OpenMode { access: Access::Write, create: true, truncate: true, append: false, exclusive: false };

fn read_all(fs: &Fs<MemOs>, fd: u32) -> alloc::vec::Vec<u8> {
    let mut buf = [0u8; 64];
    let n = fs.read(fd, &mut buf).unwrap();
    buf[..n].to_vec()
}

/// Close everything but the root and check that nothing leaked.
fn assert_clean(fs: &mut Fs<MemOs>, rootfd: u32) {
    for fd in 0..MAX_FD as u32 {
        if fd != rootfd {
            let _ = fs.close(fd);
        }
    }
    assert_eq!(fs.live_nodes(), 1, "only the root is left");
    assert_eq!(fs.os().open.get(), 0, "the virtual root has no real file");
}

#[test]
fn root_gets_the_first_number() {
    let (mut fs, rootfd) = setup();
    assert_eq!(rootfd, 0);
    assert_eq!(fs.open_files(), 1);
    assert_clean(&mut fs, rootfd);
}

#[test]
fn walks_that_end_on_a_numbered_directory() {
    let (mut fs, root) = setup();
    for p in ["/", ".", "", "/rw/..", "/../..", "sub/.."] {
        assert_eq!(fs.open_at(root, p.as_bytes()), Err(Errno::EINVAL), "{p}");
    }
    assert_eq!(fs.open_at(7, b"rw"), Err(Errno::EBADF));
    assert_eq!(fs.open_at(u32::MAX, b"rw"), Err(Errno::EBADF));
    assert_clean(&mut fs, root);
}

#[test]
fn reading_through_the_tree() {
    let (mut fs, root) = setup();
    let fd = fs.open_at(root, b"/ro/fixed").unwrap();
    assert_eq!(read_all(&fs, fd), b"do not touch");
    fs.seek(fd, -5, Whence::End).unwrap();
    assert_eq!(read_all(&fs, fd), b"touch");
    assert_eq!(fs.write(fd, b"x"), Err(Errno::EROFS));
    assert_eq!(fs.fsync(fd), Err(Errno::EROFS));
    assert_eq!(fs.truncate(fd, 0), Err(Errno::EROFS));
    assert_eq!(fs.stat(fd).unwrap().mode, S_IFREG | 0o444);
    assert_eq!(fs.stat(fd).unwrap().size, 12);
    fs.close(fd).unwrap();
    assert_eq!(fs.close(fd), Err(Errno::EBADF));

    // the same directory through another path, with ".." and "." on the way
    let fd = fs.open_at(root, b"//sub/./ro2/../ro2//fixed").unwrap();
    assert_eq!(read_all(&fs, fd), b"do not touch");
    fs.close(fd).unwrap();

    // a file is not a directory
    assert_eq!(fs.open_at(root, b"/ro/fixed/"), Err(Errno::ENOTDIR));
    assert_eq!(fs.open_at(root, b"/ro/fixed/x"), Err(Errno::ENOTDIR));
    assert_eq!(fs.open_at(root, b"/ro/nope"), Err(Errno::ENOENT));
    assert_eq!(fs.open_at(root, b"/nope"), Err(Errno::ENOENT));
    assert_eq!(fs.open_at(root, b"/gone/x"), Err(Errno::ENOENT));
    assert_clean(&mut fs, root);
}

#[test]
fn dot_dot_cannot_leave_the_tree() {
    let (mut fs, root) = setup();
    // ".." at the root stays there
    let fd = fs.open_at(root, b"/../../../ro/fixed").unwrap();
    fs.close(fd).unwrap();
    let fd = fs.open_at(root, b"../ro/../../ro/fixed").unwrap();
    fs.close(fd).unwrap();
    // ".." out of a mapped directory goes back to the virtual one
    let fd = fs.open_at(root, b"/ro/../rw/existing").unwrap();
    assert_eq!(read_all(&fs, fd), b"old");
    fs.close(fd).unwrap();
    // ".." cannot leave a numbered directory other than the root
    let dir = fs.open_at(root, b"/ro/").unwrap();
    assert_eq!(fs.open_at(dir, b"../rw/existing"), Err(Errno::ENOENT));
    assert_eq!(fs.open_at(dir, b"dir/../../rw/existing"), Err(Errno::ENOENT));
    let fd = fs.open_at(dir, b"dir/../fixed").unwrap();
    fs.close(fd).unwrap();
    assert_eq!(fs.create(dir, b"../rw/x", WRITE_NEW), Err(Errno::ENOENT));
    assert_clean(&mut fs, root);
}

#[test]
fn closing_a_directory_keeps_what_was_opened_below_it() {
    let (mut fs, root) = setup();
    let dir = fs.open_at(root, b"/ro/").unwrap();
    let fd = fs.open_at(dir, b"fixed").unwrap();
    fs.close(dir).unwrap();
    assert_eq!(read_all(&fs, fd), b"do not touch");
    assert_eq!(fs.open_at(dir, b"fixed"), Err(Errno::EBADF));
    assert!(fs.live_nodes() > 1);
    fs.close(fd).unwrap();
    assert_clean(&mut fs, root);
}

#[test]
fn the_table_fills_up_and_is_reused() {
    let (mut fs, root) = setup();
    let mut n = 0;
    loop {
        match fs.open_at(root, b"/ro/fixed") {
            Ok(fd) => {
                assert_eq!(fd as usize, n + 1, "lowest free number");
                n += 1;
            }
            Err(e) => {
                assert_eq!(e, Errno::EMFILE);
                break;
            }
        }
    }
    assert_eq!(n, MAX_FD - 1);
    // creating fails the same way and leaves nothing behind
    assert_eq!(fs.create(root, b"/rw/new", WRITE_NEW), Err(Errno::EMFILE));
    assert!(fs.os().exists("/data/rw/new"), "the file was created before the table was found full");
    fs.close(17).unwrap();
    assert_eq!(fs.open_at(root, b"/rw/existing"), Ok(17));
    assert_clean(&mut fs, root);
}

#[test]
fn the_node_limit_holds() {
    let (mut fs, root) = setup();
    let mut deep = alloc::string::String::from("/data/rw");
    for i in 0..40 {
        deep.push_str(&format!("/d{i}"));
    }
    fs.os().mkdir_p(&deep);
    fs.os().put(&format!("{deep}/f"), b"deep");
    let rel = &deep["/data".len()..];
    let path = format!("{rel}/f");
    let mut opened = 0;
    let err = loop {
        match fs.open_at(root, path.as_bytes()) {
            Ok(_) => opened += 1,
            Err(e) => break e,
        }
    };
    assert_eq!(err, Errno::EMFILE);
    // 42 nodes per file: rw, d0..d39 and f
    assert_eq!(opened, (MAX_NODES - 1) / 42);
    assert!(fs.live_nodes() <= MAX_NODES);
    assert_clean(&mut fs, root);
}

#[test]
fn writing_below_a_writable_mapping() {
    let (mut fs, root) = setup();
    let fd = fs.create(root, b"/rw/new", WRITE_NEW).unwrap();
    assert_eq!(fs.write(fd, b"hello"), Ok(5));
    assert_eq!(fs.write(fd, b""), Ok(0));
    assert_eq!(fs.write(fd, b", wor\0"), Ok(6));
    fs.fsync(fd).unwrap();
    fs.close(fd).unwrap();
    assert_eq!(fs.os().get("/data/rw/new").unwrap(), b"hello, wor\0");

    // read back; opened for reading it cannot be written by the OS
    let fd = fs.open_at(root, b"/rw/new").unwrap();
    assert_eq!(fs.stat(fd).unwrap().mode, S_IFREG | 0o664);
    assert_eq!(fs.write(fd, b"x"), Err(Errno::EBADF));
    fs.close(fd).unwrap();

    let excl = OpenMode { exclusive: true, ..WRITE_NEW };
    assert_eq!(fs.create(root, b"/rw/existing", excl), Err(Errno::EEXIST));
    let no_create = OpenMode { access: Access::Write, create: false, truncate: false, append: false, exclusive: false };
    assert_eq!(fs.create(root, b"/rw/missing", no_create), Err(Errno::ENOENT));
    let append = OpenMode { append: true, ..no_create };
    let fd = fs.create(root, b"/rw/existing", append).unwrap();
    fs.write(fd, b"+ne").unwrap();
    fs.close(fd).unwrap();
    assert_eq!(fs.os().get("/data/rw/existing").unwrap(), b"old+ne");

    let fd = fs.create(root, b"rw/t", OpenMode { access: Access::ReadWrite, ..WRITE_NEW }).unwrap();
    fs.write(fd, b"abcdef").unwrap();
    fs.truncate(fd, 3).unwrap();
    fs.close(fd).unwrap();
    assert_eq!(fs.os().get("/data/rw/t").unwrap(), b"abc");
    assert_eq!(fs.truncate(200, 0), Err(Errno::EBADF));
    assert_clean(&mut fs, root);
}

#[test]
fn read_only_places_refuse_changes() {
    let (mut fs, root) = setup();
    assert_eq!(fs.create(root, b"/ro/new", WRITE_NEW), Err(Errno::EROFS));
    assert_eq!(fs.create(root, b"/new", WRITE_NEW), Err(Errno::EROFS));
    assert_eq!(fs.create(root, b"/empty/new", WRITE_NEW), Err(Errno::EROFS));
    assert_eq!(fs.create(root, b"/rw/../ro/new", WRITE_NEW), Err(Errno::EROFS));
    assert_eq!(fs.create(root, b"/rw/../../../x", WRITE_NEW), Err(Errno::EROFS));
    assert_eq!(fs.unlink(root, b"/ro/fixed", false), Err(Errno::EROFS));
    assert_eq!(fs.mkdir(root, b"/ro/d", 0o755), Err(Errno::EROFS));
    assert_eq!(fs.mkdir(root, b"/d", 0o755), Err(Errno::EROFS));
    assert_eq!(fs.rename(root, b"/ro/fixed", b"/ro/gone"), Err(Errno::EXDEV));
    assert_eq!(fs.rename(root, b"/rw/existing", b"/ro/x"), Err(Errno::EXDEV));
    assert_eq!(fs.rename(root, b"/ro/fixed", b"/rw/x"), Err(Errno::EXDEV));
    assert_eq!(fs.os().get("/data/ro/fixed").unwrap(), b"do not touch");
    // names that are not one new entry
    for bad in ["", "/rw/dir/", "/rw/.", "/rw/..", "/"] {
        assert_eq!(fs.create(root, bad.as_bytes(), WRITE_NEW), Err(Errno::EINVAL), "{bad}");
    }
    assert_eq!(fs.create(root, b"/rw/missing-dir/f", WRITE_NEW), Err(Errno::ENOENT));
    assert_clean(&mut fs, root);
}

#[test]
fn rename_unlink_mkdir() {
    let (mut fs, root) = setup();
    fs.rename(root, b"/rw/existing", b"/rw/renamed").unwrap();
    assert!(!fs.os().exists("/data/rw/existing"));
    fs.mkdir(root, b"/rw/sub", 0o4755).unwrap();
    fs.rename(root, b"/rw/renamed", b"/rw/sub/../sub/moved").unwrap();
    assert_eq!(fs.os().get("/data/rw/sub/moved").unwrap(), b"old");
    assert_eq!(fs.rename(root, b"/rw/nope", b"/rw/x"), Err(Errno::ENOENT));
    assert_eq!(fs.rename(root, b"", b"/rw/x"), Err(Errno::EINVAL));
    assert_eq!(fs.rename(root, b"/nope/x", b"/rw/"), Err(Errno::EINVAL), "names are checked before walking");
    assert_eq!(fs.mkdir(root, b"/rw/sub", 0o755), Err(Errno::EEXIST));
    assert_eq!(fs.unlink(root, b"/rw/sub", true), Err(Errno::ENOTEMPTY));
    assert_eq!(fs.unlink(root, b"/rw/sub", false), Err(Errno::EISDIR));
    fs.unlink(root, b"/rw/sub/moved", false).unwrap();
    fs.unlink(root, b"/rw/sub", true).unwrap();
    assert_eq!(fs.unlink(root, b"/rw/sub", true), Err(Errno::ENOENT));
    assert_clean(&mut fs, root);
}

#[test]
fn virtual_and_empty_directories() {
    let (mut fs, root) = setup();
    let mut name = [0xffu8; 255];
    assert_eq!(fs.stat(root).unwrap().mode, 0o555, "no file type, like the C version");
    assert_eq!(fs.read(root, &mut name), Err(Errno::ENOSYS));
    assert_eq!(fs.seek(root, 0, Whence::Set), Err(Errno::ENOSYS));
    assert_eq!(fs.read_dir(root, &mut name), Err(Errno::ENOSYS));
    assert_eq!(fs.write(root, b"x"), Err(Errno::EROFS));

    let e = fs.open_at(root, b"/empty/").unwrap();
    assert_eq!(fs.stat(e).unwrap().mode, S_IFDIR | 0o555);
    assert_eq!(fs.read(e, &mut name), Ok(0));
    assert_eq!(fs.seek(e, 10, Whence::Set), Ok(()));
    fs.read_dir(e, &mut name).unwrap();
    assert_eq!(name, [0; 255]);
    assert_eq!(fs.open_at(root, b"/empty/x"), Err(Errno::ENOENT));
    fs.close(e).unwrap();
    assert_clean(&mut fs, root);
}

#[test]
fn directory_listing() {
    let (mut fs, root) = setup();
    let long = "n".repeat(300);
    fs.os().put(&format!("/data/ro/{long}"), b"");
    let d = fs.open_at(root, b"/ro").unwrap();
    assert_eq!(fs.stat(d).unwrap().mode, S_IFDIR | 0o555);
    let mut seen = alloc::vec::Vec::new();
    loop {
        let mut name = [0xffu8; 255];
        fs.read_dir(d, &mut name).unwrap();
        if name[0] == 0 {
            break;
        }
        assert_eq!(name[254], 0, "always terminated");
        let n = name.iter().position(|&b| b == 0).unwrap();
        seen.push(alloc::string::String::from_utf8(name[..n].to_vec()).unwrap());
    }
    assert!(seen.contains(&"fixed".into()) && seen.contains(&"dir".into()) && seen.contains(&"..".into()));
    assert!(seen.contains(&"n".repeat(254)), "long names are cut to 254 bytes");
    // a file has no entries
    let f = fs.open_at(root, b"/ro/fixed").unwrap();
    assert_eq!(fs.read_dir(f, &mut [0; 255]), Err(Errno::ENOTDIR));
    assert_clean(&mut fs, root);
}

#[test]
fn closing_the_root_stops_absolute_walks() {
    let (mut fs, root) = setup();
    let d = fs.open_at(root, b"/ro/").unwrap();
    fs.close(root).unwrap();
    assert_eq!(fs.open_at(d, b"fixed"), Err(Errno::EBADF));
    assert_eq!(fs.open_at(root, b"/ro/fixed"), Err(Errno::EBADF));
    fs.close(d).unwrap();
    assert_eq!(fs.live_nodes(), 0);
    assert_eq!(fs.os().open.get(), 0);
}
