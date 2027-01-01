// SPDX-License-Identifier: GPL-3.0-or-later
//! Open files of the served tree and their file numbers.
//!
//! Every open file or directory is a node in a slab. A node holds a counted
//! reference to the node it was opened from (its parent), so that `..` can
//! go back up, and a file number holds a reference to its node. A node lives
//! as long as anything refers to it. In the C version the parents were owned
//! by the one file that was opened below them, and closing a directory that
//! other files were opened from freed it under them; here that cannot happen.
//!
//! Path rules (as in the C version): a path that starts with `/` starts at
//! the root, any other at the given directory. `..` stays at the root, and
//! cannot leave a directory that has a file number other than the root
//! (`ENOENT`): the remote processor must not walk out of the search
//! directories. A walk that ends on a directory that already has a file
//! number (`/`, `.`, `x/..`) does not get a second one (`EINVAL`).
//!
//! Below a writable mapping, no segment of a path may be a symbolic link
//! (`ELOOP`), so neither reads nor writes there can leave the mapping.

use alloc::vec::Vec;

use crate::Errno;
use crate::os::{OpenMode, Os, S_IFDIR, S_IFREG, Stat, Whence};
use crate::path::{NameBuf, Segments, split_name, split_root};
use crate::tree::{Entry, EntryId, Tree};

/// The size of the file-number table.
pub const MAX_FD: usize = 256;

/// At most this many files and directories are open at once (with the
/// directories that open files were reached through).
pub const MAX_NODES: usize = 16 * MAX_FD;

type NodeId = usize;

enum Kind<O: Os> {
    /// A virtual directory of the tree.
    Virt(EntryId),
    /// A real file or directory. `writable` if it is below a writable mapping.
    Real { file: O::File, writable: bool, dir: Option<O::Dir> },
    /// A missing directory of a "map or empty" entry.
    Empty,
}

struct Node<O: Os> {
    kind: Kind<O>,
    parent: Option<NodeId>,
    /// References: children, the file number, and walks in progress.
    refs: u32,
    /// Whether the node has a file number.
    numbered: bool,
}

pub struct Fs<O: Os> {
    os: O,
    tree: Tree,
    root_entry: EntryId,
    nodes: Vec<Option<Node<O>>>,
    free: Vec<NodeId>,
    /// Nodes alive (`Some` slots of `nodes`).
    live: usize,
    fds: [Option<NodeId>; MAX_FD],
    root_fd: Option<u32>,
}

impl<O: Os> core::fmt::Debug for Fs<O> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Fs")
            .field("open_files", &self.open_files())
            .field("live_nodes", &self.live_nodes())
            .field("root_fd", &self.root_fd)
            .finish()
    }
}

fn mode_of(writable: bool, is_dir: bool) -> u32 {
    let w = if writable { 0o220 } else { 0 };
    if is_dir { S_IFDIR | 0o555 | w } else { S_IFREG | 0o444 | w }
}

impl<O: Os> Fs<O> {
    pub fn new(os: O, tree: Tree, root: EntryId) -> Self {
        Self { os, tree, root_entry: root, nodes: Vec::new(), free: Vec::new(), live: 0, fds: [None; MAX_FD], root_fd: None }
    }

    pub fn os(&self) -> &O {
        &self.os
    }

    /// How many file numbers are in use.
    pub fn open_files(&self) -> usize {
        self.fds.iter().filter(|f| f.is_some()).count()
    }

    /// How many nodes are alive (for tests: nothing must leak).
    pub fn live_nodes(&self) -> usize {
        self.live
    }

    // ---- the node slab ---------------------------------------------------

    fn node(&self, id: NodeId) -> Result<&Node<O>, Errno> {
        self.nodes.get(id).and_then(Option::as_ref).ok_or(Errno::EBADF)
    }

    fn node_mut(&mut self, id: NodeId) -> Result<&mut Node<O>, Errno> {
        self.nodes.get_mut(id).and_then(Option::as_mut).ok_or(Errno::EBADF)
    }

    fn incref(&mut self, id: NodeId) -> Result<(), Errno> {
        let n = self.node_mut(id)?;
        n.refs = n.refs.checked_add(1).ok_or(Errno::EMFILE)?;
        Ok(())
    }

    /// Drop a reference; free the node, and then its parents, when nothing
    /// refers to them any more.
    fn decref(&mut self, mut id: NodeId) {
        loop {
            let Some(slot) = self.nodes.get_mut(id) else { return };
            let Some(node) = slot.as_mut() else { return };
            node.refs = node.refs.saturating_sub(1);
            if node.refs > 0 {
                return;
            }
            let parent = node.parent;
            // Dropping the node closes its file and directory stream.
            *slot = None;
            self.free.push(id);
            self.live = self.live.saturating_sub(1);
            match parent {
                Some(p) => id = p,
                None => return,
            }
        }
    }

    /// A new node with one reference (the caller's), holding one on `parent`.
    fn add_node(&mut self, kind: Kind<O>, parent: Option<NodeId>) -> Result<NodeId, Errno> {
        if self.live_nodes() >= MAX_NODES {
            return Err(Errno::EMFILE);
        }
        if let Some(p) = parent {
            self.incref(p)?;
        }
        let node = Some(Node { kind, parent, refs: 1, numbered: false });
        self.live += 1;
        match self.free.pop() {
            Some(id) => {
                if let Some(slot) = self.nodes.get_mut(id) {
                    *slot = node;
                }
                Ok(id)
            }
            None => {
                self.nodes.push(node);
                Ok(self.nodes.len() - 1)
            }
        }
    }

    // ---- file numbers ----------------------------------------------------

    fn fd_node(&self, fd: u32) -> Result<NodeId, Errno> {
        self.fds.get(fd as usize).copied().flatten().ok_or(Errno::EBADF)
    }

    /// Give a node (and the caller's reference to it) the lowest free number.
    fn number(&mut self, id: NodeId) -> Result<u32, Errno> {
        let Some(fd) = self.fds.iter().position(Option::is_none) else {
            self.decref(id);
            return Err(Errno::EMFILE);
        };
        if let Some(slot) = self.fds.get_mut(fd) {
            *slot = Some(id);
        }
        self.node_mut(id)?.numbered = true;
        // MAX_FD fits in u32.
        Ok(fd as u32)
    }

    /// Open the root of the tree; it gets the lowest free file number.
    pub fn open_root(&mut self) -> Result<u32, Errno> {
        let kind = self.open_entry(self.root_entry, true)?;
        let id = self.add_node(kind, None)?;
        let fd = self.number(id)?;
        self.root_fd = Some(fd);
        Ok(fd)
    }

    pub fn close(&mut self, fd: u32) -> Result<(), Errno> {
        let id = self.fd_node(fd)?;
        if let Some(slot) = self.fds.get_mut(fd as usize) {
            *slot = None;
        }
        if self.root_fd == Some(fd) {
            self.root_fd = None;
        }
        self.node_mut(id)?.numbered = false;
        self.decref(id);
        Ok(())
    }

    // ---- walking ---------------------------------------------------------

    fn open_entry(&self, entry: EntryId, expect_dir: bool) -> Result<Kind<O>, Errno> {
        Ok(match self.tree.entry(entry).ok_or(Errno::ENOENT)? {
            Entry::Dir(_) => Kind::Virt(entry),
            Entry::Map { path, writable } => {
                Kind::Real { file: self.os.open(path, expect_dir)?, writable: *writable, dir: None }
            }
            Entry::MapOrEmpty(path) => match self.os.open(path, expect_dir) {
                Ok(file) => Kind::Real { file, writable: false, dir: None },
                Err(_) => Kind::Empty,
            },
        })
    }

    /// Open `seg` below node `dir` as a new node (one reference, the caller's).
    fn open_child(&mut self, dir: NodeId, seg: &[u8], expect_dir: bool) -> Result<NodeId, Errno> {
        let kind = match &self.node(dir)?.kind {
            Kind::Virt(entry) => {
                let child = self.tree.child(*entry, seg).ok_or(Errno::ENOENT)?;
                self.open_entry(child, expect_dir)?
            }
            Kind::Real { file, writable, .. } => {
                let mut name = NameBuf::new();
                // Below a writable mapping no symbolic link is followed, in
                // any segment: a link to a directory outside the tree would
                // let writes escape it. Read-only mappings follow them
                // (firmware trees are often links).
                let file = self.os.open_at(file, name.cstr(seg)?, expect_dir, *writable)?;
                Kind::Real { file, writable: *writable, dir: None }
            }
            Kind::Empty => return Err(Errno::ENOENT),
        };
        self.add_node(kind, Some(dir))
    }

    /// One step up from `cur` (which the caller holds a reference to).
    fn step_up(&mut self, cur: NodeId, root: NodeId) -> Result<NodeId, Errno> {
        let node = self.node(cur)?;
        if cur == root {
            return Ok(cur);
        }
        if node.numbered {
            return Err(Errno::ENOENT);
        }
        let Some(parent) = node.parent else { return Ok(cur) };
        self.incref(parent)?;
        self.decref(cur);
        Ok(parent)
    }

    /// Resolve `path` from file number `dirfd` (or from the root if it is
    /// absolute). Returns the node it ends on, with a reference for the
    /// caller.
    fn walk(&mut self, dirfd: u32, path: &[u8]) -> Result<NodeId, Errno> {
        let (absolute, rest) = split_root(path);
        let root = self.root_fd.ok_or(Errno::EBADF).and_then(|fd| self.fd_node(fd))?;
        let mut cur = if absolute { root } else { self.fd_node(dirfd)? };
        self.incref(cur)?;

        for (seg, expect_dir) in Segments::new(rest) {
            let step = match seg {
                b"." => Ok(cur),
                b".." => self.step_up(cur, root),
                // The child holds its own reference to `cur`.
                _ => self.open_child(cur, seg, expect_dir).inspect(|_| self.decref(cur)),
            };
            match step {
                Ok(next) => cur = next,
                Err(e) => {
                    self.decref(cur);
                    return Err(e);
                }
            }
        }
        Ok(cur)
    }

    /// Open `path` (relative to `dirfd` unless absolute) for reading.
    pub fn open_at(&mut self, dirfd: u32, path: &[u8]) -> Result<u32, Errno> {
        let id = self.walk(dirfd, path)?;
        if self.node(id)?.numbered {
            self.decref(id);
            return Err(Errno::EINVAL);
        }
        self.number(id)
    }

    // ---- reading ---------------------------------------------------------

    fn fd_kind(&self, fd: u32) -> Result<&Kind<O>, Errno> {
        Ok(&self.node(self.fd_node(fd)?)?.kind)
    }

    pub fn read(&self, fd: u32, buf: &mut [u8]) -> Result<usize, Errno> {
        match self.fd_kind(fd)? {
            Kind::Real { file, .. } => self.os.read(file, buf),
            Kind::Empty => Ok(0),
            Kind::Virt(_) => Err(Errno::ENOSYS),
        }
    }

    pub fn seek(&self, fd: u32, off: i64, whence: Whence) -> Result<(), Errno> {
        match self.fd_kind(fd)? {
            Kind::Real { file, .. } => self.os.seek(file, off, whence),
            Kind::Empty => Ok(()),
            Kind::Virt(_) => Err(Errno::ENOSYS),
        }
    }

    pub fn stat(&self, fd: u32) -> Result<Stat, Errno> {
        Ok(match self.fd_kind(fd)? {
            Kind::Real { file, writable, .. } => {
                let p = self.os.stat(file)?;
                Stat { mode: mode_of(*writable, p.is_dir), size: p.size, atime: p.atime, mtime: p.mtime, ctime: p.ctime }
            }
            Kind::Empty => Stat { mode: mode_of(false, true), ..Stat::default() },
            // The C version reports virtual directories without a file type.
            Kind::Virt(_) => Stat { mode: 0o555, ..Stat::default() },
        })
    }

    /// Read the next entry of directory `fd` into `name` as a C string,
    /// truncated to fit; an empty name means the end of the directory.
    pub fn read_dir(&mut self, fd: u32, name: &mut [u8]) -> Result<(), Errno> {
        name.fill(0);
        let id = self.fd_node(fd)?;
        let Self { os, nodes, .. } = self;
        let node = nodes.get_mut(id).and_then(Option::as_mut).ok_or(Errno::EBADF)?;
        match &mut node.kind {
            Kind::Real { file, dir, .. } => {
                let stream = match dir {
                    Some(d) => d,
                    None => dir.insert(os.open_dir(file)?),
                };
                if let Some(entry) = os.read_dir(stream)? {
                    let n = entry.len().min(name.len().saturating_sub(1));
                    if let (Some(dst), Some(src)) = (name.get_mut(..n), entry.get(..n)) {
                        dst.copy_from_slice(src);
                    }
                }
                Ok(())
            }
            Kind::Empty => Ok(()),
            Kind::Virt(_) => Err(Errno::ENOSYS),
        }
    }

    // ---- writing ---------------------------------------------------------

    fn writable_file(&self, fd: u32) -> Result<&O::File, Errno> {
        match self.fd_kind(fd)? {
            Kind::Real { file, writable: true, .. } => Ok(file),
            _ => Err(Errno::EROFS),
        }
    }

    /// Write all of `buf`. Returns how much was written; an error after some
    /// data was written returns the amount written so far.
    pub fn write(&self, fd: u32, buf: &[u8]) -> Result<usize, Errno> {
        let file = self.writable_file(fd)?;
        let mut done = 0;
        while let Some(rest) = buf.get(done..).filter(|r| !r.is_empty()) {
            match self.os.write(file, rest) {
                Ok(0) => break,
                Ok(n) => done += n.min(rest.len()),
                Err(Errno::EINTR) => {}
                Err(e) if done == 0 => return Err(e),
                Err(_) => break,
            }
        }
        Ok(done)
    }

    pub fn fsync(&self, fd: u32) -> Result<(), Errno> {
        self.os.fsync(self.writable_file(fd)?)
    }

    pub fn truncate(&self, fd: u32, len: u64) -> Result<(), Errno> {
        self.os.truncate(self.writable_file(fd)?, len)
    }

    /// Walk to the directory part of `name`; returns the directory node (with
    /// a reference for the caller) and the last segment.
    fn parent_of<'n>(&mut self, dirfd: u32, name: &'n [u8]) -> Result<(NodeId, &'n [u8]), Errno> {
        let (dir, base) = split_name(name)?;
        Ok((self.walk(dirfd, dir)?, base))
    }

    /// Run `f` on the real directory of a writable node, or fail with `EROFS`.
    fn in_writable_dir<T>(&self, dir: NodeId, f: impl FnOnce(&O, &O::File) -> Result<T, Errno>) -> Result<T, Errno> {
        match &self.node(dir)?.kind {
            Kind::Real { file, writable: true, .. } => f(&self.os, file),
            _ => Err(Errno::EROFS),
        }
    }

    /// Open or create the file `name` (only below a writable mapping).
    pub fn create(&mut self, dirfd: u32, name: &[u8], mode: OpenMode) -> Result<u32, Errno> {
        let (parent, base) = self.parent_of(dirfd, name)?;
        let mut cname = NameBuf::new();
        let opened = self.in_writable_dir(parent, |os, dir| os.create_at(dir, cname.cstr(base)?, mode));
        let added = opened.and_then(|file| self.add_node(Kind::Real { file, writable: true, dir: None }, Some(parent)));
        self.decref(parent);
        self.number(added?)
    }

    pub fn rename(&mut self, dirfd: u32, old: &[u8], new: &[u8]) -> Result<(), Errno> {
        // Both names are checked before anything is opened, as in the C version.
        let (old_dir, old_base) = split_name(old)?;
        let (new_dir, new_base) = split_name(new)?;
        let from = self.walk(dirfd, old_dir)?;
        let result = self.walk(dirfd, new_dir).and_then(|to| {
            let r = self.rename_between(from, old_base, to, new_base);
            self.decref(to);
            r
        });
        self.decref(from);
        result
    }

    fn rename_between(&self, old_dir: NodeId, old: &[u8], new_dir: NodeId, new: &[u8]) -> Result<(), Errno> {
        let (Kind::Real { file: from, writable: true, .. }, Kind::Real { file: to, writable: true, .. }) =
            (&self.node(old_dir)?.kind, &self.node(new_dir)?.kind)
        else {
            // Only writable mappings rename, and only among themselves.
            return Err(Errno::EXDEV);
        };
        let (mut a, mut b) = (NameBuf::new(), NameBuf::new());
        self.os.rename_at(from, a.cstr(old)?, to, b.cstr(new)?)
    }

    /// Remove the file (or empty directory, if `is_dir`) `name`.
    pub fn unlink(&mut self, dirfd: u32, name: &[u8], is_dir: bool) -> Result<(), Errno> {
        let (dir, base) = self.parent_of(dirfd, name)?;
        let mut cname = NameBuf::new();
        let r = self.in_writable_dir(dir, |os, d| os.unlink_at(d, cname.cstr(base)?, is_dir));
        self.decref(dir);
        r
    }

    /// Create directory `name`; mode bits above 0777 are dropped.
    pub fn mkdir(&mut self, dirfd: u32, name: &[u8], mode: u32) -> Result<(), Errno> {
        let (dir, base) = self.parent_of(dirfd, name)?;
        let mut cname = NameBuf::new();
        let r = self.in_writable_dir(dir, |os, d| os.mkdir_at(d, cname.cstr(base)?, mode & 0o777));
        self.decref(dir);
        r
    }
}
