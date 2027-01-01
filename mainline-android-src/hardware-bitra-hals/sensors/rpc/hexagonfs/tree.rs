// SPDX-License-Identifier: GPL-3.0-or-later
//! The static description of the served tree.
//!
//! The tree is built once at startup (bottom-up, like `rpcd_builder.c`) and
//! never changes. An entry may appear in several directories (the C version
//! uses this for "hard links" such as `/persist` and `/mnt/vendor/persist`).

use alloc::ffi::CString;
use alloc::string::String;
use alloc::vec::Vec;

/// An entry of a [`Tree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryId(u32);

#[derive(Debug)]
pub(crate) enum Entry {
    /// A virtual directory.
    Dir(Vec<EntryId>),
    /// A real file or directory; below a writable one, files can be created,
    /// written, renamed and removed.
    Map { path: CString, writable: bool },
    /// A real directory that appears empty if it cannot be opened.
    MapOrEmpty(CString),
}

#[derive(Debug, Default)]
pub struct Tree {
    names: Vec<String>,
    entries: Vec<Entry>,
}

impl Tree {
    pub fn new() -> Self {
        Self::default()
    }

    fn add(&mut self, name: &str, entry: Entry) -> EntryId {
        // A tree has a handful of entries; u32 is plenty.
        let id = EntryId(self.entries.len() as u32);
        self.names.push(String::from(name));
        self.entries.push(entry);
        id
    }

    /// A virtual directory with these entries.
    pub fn dir(&mut self, name: &str, children: &[EntryId]) -> EntryId {
        self.add(name, Entry::Dir(children.to_vec()))
    }

    /// A read-only mapping of a real file or directory.
    pub fn map(&mut self, name: &str, path: CString) -> EntryId {
        self.add(name, Entry::Map { path, writable: false })
    }

    /// A mapping of a real directory below which the remote processor may
    /// create, write, rename and remove files.
    pub fn map_rw(&mut self, name: &str, path: CString) -> EntryId {
        self.add(name, Entry::Map { path, writable: true })
    }

    /// A read-only mapping of a real directory that appears empty when it is
    /// missing.
    pub fn map_or_empty(&mut self, name: &str, path: CString) -> EntryId {
        self.add(name, Entry::MapOrEmpty(path))
    }

    pub(crate) fn entry(&self, id: EntryId) -> Option<&Entry> {
        self.entries.get(id.0 as usize)
    }

    /// The entry called `name` in directory `dir`.
    pub(crate) fn child(&self, dir: EntryId, name: &[u8]) -> Option<EntryId> {
        let Entry::Dir(children) = self.entry(dir)? else { return None };
        children
            .iter()
            .copied()
            .find(|c| self.names.get(c.0 as usize).is_some_and(|n| n.as_bytes() == name))
    }
}
