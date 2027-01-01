// SPDX-License-Identifier: GPL-3.0-or-later
//! An in-memory operating system for the unit tests (also usable under Miri).

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::ffi::CStr;

use crate::os::{Access, OpenMode, Os, PhysStat, Whence};
use crate::Errno;

#[derive(Clone, Debug)]
enum MemNode {
    Dir,
    File(Vec<u8>),
}

#[derive(Default)]
pub(crate) struct MemOs {
    nodes: RefCell<BTreeMap<String, MemNode>>,
    /// Files currently open (to find leaks).
    pub(crate) open: Rc<Cell<isize>>,
}

pub(crate) struct MemFile {
    path: String,
    pos: Cell<usize>,
    access: Access,
    append: bool,
    open: Rc<Cell<isize>>,
}

impl Drop for MemFile {
    fn drop(&mut self) {
        self.open.set(self.open.get() - 1);
    }
}

pub(crate) struct MemDir {
    names: Vec<String>,
    next: usize,
}

fn name_of(c: &CStr) -> &str {
    c.to_str().unwrap()
}

fn join(dir: &str, name: &str) -> String {
    if dir == "/" { alloc::format!("/{name}") } else { alloc::format!("{dir}/{name}") }
}

fn parent_of(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(i) => &path[..i],
        None => "/",
    }
}

impl MemOs {
    pub(crate) fn new() -> Self {
        let os = Self::default();
        os.mkdir_p("/");
        os
    }

    pub(crate) fn mkdir_p(&self, path: &str) {
        let mut cur = String::new();
        self.nodes.borrow_mut().insert("/".to_string(), MemNode::Dir);
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            cur.push('/');
            cur.push_str(seg);
            self.nodes.borrow_mut().insert(cur.clone(), MemNode::Dir);
        }
    }

    pub(crate) fn put(&self, path: &str, data: &[u8]) {
        self.nodes.borrow_mut().insert(path.to_string(), MemNode::File(data.to_vec()));
    }

    pub(crate) fn get(&self, path: &str) -> Option<Vec<u8>> {
        match self.nodes.borrow().get(path)? {
            MemNode::File(d) => Some(d.clone()),
            MemNode::Dir => None,
        }
    }

    pub(crate) fn exists(&self, path: &str) -> bool {
        self.nodes.borrow().contains_key(path)
    }

    fn handle(&self, path: String, access: Access, append: bool) -> MemFile {
        self.open.set(self.open.get() + 1);
        MemFile { path, pos: Cell::new(0), access, append, open: self.open.clone() }
    }

    fn open_path(&self, path: String, dir: bool) -> Result<MemFile, Errno> {
        match self.nodes.borrow().get(&path) {
            None => return Err(Errno::ENOENT),
            Some(MemNode::File(_)) if dir => return Err(Errno::ENOTDIR),
            Some(_) => {}
        }
        Ok(self.handle(path, Access::Read, false))
    }

    fn dir_path(&self, dir: &MemFile) -> Result<String, Errno> {
        match self.nodes.borrow().get(&dir.path) {
            Some(MemNode::Dir) => Ok(dir.path.clone()),
            Some(_) => Err(Errno::ENOTDIR),
            None => Err(Errno::ENOENT),
        }
    }

    fn children(&self, dir: &str) -> Vec<String> {
        self.nodes
            .borrow()
            .keys()
            .filter(|k| k.as_str() != dir && parent_of(k) == dir)
            .map(|k| k[k.rfind('/').unwrap() + 1..].to_string())
            .collect()
    }
}

impl Os for MemOs {
    type File = MemFile;
    type Dir = MemDir;

    fn open(&self, path: &CStr, dir: bool) -> Result<MemFile, Errno> {
        let p = name_of(path).trim_end_matches('/');
        self.open_path(if p.is_empty() { "/".to_string() } else { p.to_string() }, dir)
    }

    fn open_at(&self, dir: &MemFile, name: &CStr, expect_dir: bool, _no_follow: bool) -> Result<MemFile, Errno> {
        let d = self.dir_path(dir)?;
        self.open_path(join(&d, name_of(name)), expect_dir)
    }

    fn create_at(&self, dir: &MemFile, name: &CStr, mode: OpenMode) -> Result<MemFile, Errno> {
        let path = join(&self.dir_path(dir)?, name_of(name));
        let existing = self.nodes.borrow().get(&path).cloned();
        match existing {
            Some(_) if mode.create && mode.exclusive => return Err(Errno::EEXIST),
            Some(MemNode::Dir) => return Err(Errno::EISDIR),
            None if !mode.create => return Err(Errno::ENOENT),
            None => self.put(&path, b""),
            Some(MemNode::File(_)) if mode.truncate => self.put(&path, b""),
            Some(MemNode::File(_)) => {}
        }
        Ok(self.handle(path, mode.access, mode.append))
    }

    fn read(&self, f: &MemFile, buf: &mut [u8]) -> Result<usize, Errno> {
        if f.access == Access::Write {
            return Err(Errno::EBADF);
        }
        let nodes = self.nodes.borrow();
        let Some(MemNode::File(data)) = nodes.get(&f.path) else { return Err(Errno::EISDIR) };
        let start = f.pos.get().min(data.len());
        let n = buf.len().min(data.len() - start);
        buf[..n].copy_from_slice(&data[start..start + n]);
        f.pos.set(start + n);
        Ok(n)
    }

    fn write(&self, f: &MemFile, buf: &[u8]) -> Result<usize, Errno> {
        if f.access == Access::Read {
            return Err(Errno::EBADF);
        }
        let mut nodes = self.nodes.borrow_mut();
        let Some(MemNode::File(data)) = nodes.get_mut(&f.path) else { return Err(Errno::EISDIR) };
        let start = if f.append { data.len() } else { f.pos.get() };
        if data.len() < start + buf.len() {
            data.resize(start + buf.len(), 0);
        }
        data[start..start + buf.len()].copy_from_slice(buf);
        f.pos.set(start + buf.len());
        Ok(buf.len())
    }

    fn seek(&self, f: &MemFile, off: i64, whence: Whence) -> Result<(), Errno> {
        let len = match self.nodes.borrow().get(&f.path) {
            Some(MemNode::File(d)) => d.len() as i64,
            _ => 0,
        };
        let base = match whence {
            Whence::Set => 0,
            Whence::Cur => f.pos.get() as i64,
            Whence::End => len,
        };
        let pos = base.checked_add(off).filter(|&p| p >= 0).ok_or(Errno::EINVAL)?;
        f.pos.set(pos as usize);
        Ok(())
    }

    fn stat(&self, f: &MemFile) -> Result<PhysStat, Errno> {
        match self.nodes.borrow().get(&f.path) {
            Some(MemNode::Dir) => Ok(PhysStat { is_dir: true, ..PhysStat::default() }),
            Some(MemNode::File(d)) => Ok(PhysStat { size: d.len() as u64, ..PhysStat::default() }),
            None => Err(Errno::ENOENT),
        }
    }

    fn fsync(&self, _f: &MemFile) -> Result<(), Errno> {
        Ok(())
    }

    fn truncate(&self, f: &MemFile, len: u64) -> Result<(), Errno> {
        if f.access == Access::Read {
            return Err(Errno::EINVAL);
        }
        let mut nodes = self.nodes.borrow_mut();
        let Some(MemNode::File(data)) = nodes.get_mut(&f.path) else { return Err(Errno::EISDIR) };
        data.resize(len as usize, 0);
        Ok(())
    }

    fn rename_at(&self, od: &MemFile, old: &CStr, nd: &MemFile, new: &CStr) -> Result<(), Errno> {
        let from = join(&self.dir_path(od)?, name_of(old));
        let to = join(&self.dir_path(nd)?, name_of(new));
        let node = self.nodes.borrow_mut().remove(&from).ok_or(Errno::ENOENT)?;
        self.nodes.borrow_mut().insert(to, node);
        Ok(())
    }

    fn unlink_at(&self, dir: &MemFile, name: &CStr, is_dir: bool) -> Result<(), Errno> {
        let path = join(&self.dir_path(dir)?, name_of(name));
        let node = self.nodes.borrow().get(&path).cloned().ok_or(Errno::ENOENT)?;
        match (node, is_dir) {
            (MemNode::Dir, false) => return Err(Errno::EISDIR),
            (MemNode::File(_), true) => return Err(Errno::ENOTDIR),
            (MemNode::Dir, true) if !self.children(&path).is_empty() => return Err(Errno::ENOTEMPTY),
            _ => {}
        }
        self.nodes.borrow_mut().remove(&path);
        Ok(())
    }

    fn mkdir_at(&self, dir: &MemFile, name: &CStr, _mode: u32) -> Result<(), Errno> {
        let path = join(&self.dir_path(dir)?, name_of(name));
        if self.exists(&path) {
            return Err(Errno::EEXIST);
        }
        self.nodes.borrow_mut().insert(path, MemNode::Dir);
        Ok(())
    }

    fn open_dir(&self, dir: &MemFile) -> Result<MemDir, Errno> {
        let path = self.dir_path(dir)?;
        let mut names = alloc::vec![".".to_string(), "..".to_string()];
        names.extend(self.children(&path));
        Ok(MemDir { names, next: 0 })
    }

    fn read_dir<'d>(&self, dir: &'d mut MemDir) -> Result<Option<&'d [u8]>, Errno> {
        let i = dir.next;
        dir.next += 1;
        Ok(dir.names.get(i).map(|n| n.as_bytes()))
    }
}
