//! What the right panel shows for the selected entry: the first lines of a
//! text file, or what's inside a folder.
//!
//! Loading is cheap but not free (it reads the disk), so `App` caches the
//! last preview and only reloads when the selection, its mtime/size, or the
//! hidden-files setting changes.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::entry::Entry;

/// How much of a file to read for the preview.
const MAX_BYTES: u64 = 64 * 1024;
/// How many lines to keep (more than any panel is tall).
const MAX_LINES: usize = 300;
/// How many folder entries to list.
const MAX_ENTRIES: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    /// nothing worth showing (`..`, special files).
    Nothing,
    Text(Vec<String>),
    /// a folder's contents; `more` is how many didn't fit.
    Folder {
        entries: Vec<Entry>,
        more: usize,
    },
    Empty,
    Binary,
    Error(String),
}

/// Identifies what a cached preview was made from.
#[derive(Clone, PartialEq, Eq)]
pub struct Key {
    path: PathBuf,
    mtime: Option<SystemTime>,
    size: u64,
    show_hidden: bool,
}

impl Key {
    pub fn of(entry: &Entry, show_hidden: bool) -> Key {
        Key {
            path: entry.path.clone(),
            mtime: entry.mtime,
            size: entry.size,
            show_hidden,
        }
    }
}

pub fn load(entry: &Entry, show_hidden: bool) -> Preview {
    if entry.name == ".." {
        return Preview::Nothing;
    }
    if entry.is_dir {
        return folder(&entry.path, show_hidden);
    }
    // follow symlinks: a link to a text file previews the text.
    match fs::metadata(&entry.path) {
        Ok(m) if m.is_file() => text(&entry.path),
        // fifos, sockets, devices: opening one could block forever.
        Ok(_) => Preview::Nothing,
        Err(err) => Preview::Error(err.to_string()),
    }
}

fn text(path: &Path) -> Preview {
    let mut head = Vec::new();
    let read = fs::File::open(path).and_then(|f| f.take(MAX_BYTES).read_to_end(&mut head));
    if let Err(err) = read {
        return Preview::Error(err.to_string());
    }
    if head.is_empty() {
        return Preview::Empty;
    }
    // same trick as git: text doesn't contain NUL bytes.
    if head.contains(&0) {
        return Preview::Binary;
    }
    let text = String::from_utf8_lossy(&head);
    let lines = text
        .lines()
        .take(MAX_LINES)
        .map(|line| line.replace('\t', "    ").replace('\r', ""))
        .collect();
    Preview::Text(lines)
}

/// List a folder without stat-ing every entry: the d_type from readdir is
/// enough to tell folders from files, and this runs every time the cursor
/// lands on a folder.
fn folder(path: &Path, show_hidden: bool) -> Preview {
    let rd = match fs::read_dir(path) {
        Ok(rd) => rd,
        Err(err) => return Preview::Error(err.to_string()),
    };
    let mut entries = Vec::new();
    let mut more = 0;
    for dirent in rd.flatten() {
        let name = dirent.file_name().to_string_lossy().to_string();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        if entries.len() >= MAX_ENTRIES {
            more += 1;
            continue;
        }
        let ft = dirent.file_type().ok();
        let is_symlink = ft.is_some_and(|t| t.is_symlink());
        let is_dir = if is_symlink {
            dirent.path().is_dir()
        } else {
            ft.is_some_and(|t| t.is_dir())
        };
        entries.push(Entry {
            name,
            path: dirent.path(),
            is_dir,
            is_symlink,
            is_exec: false,
            size: 0,
            mode: 0,
            uid: 0,
            gid: 0,
            mtime: None,
            looks_binary: false,
        });
    }
    if entries.is_empty() && more == 0 {
        return Preview::Empty;
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Preview::Folder { entries, more }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn scratch(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lazyfm-preview-{name}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry_for(dir: &Path, name: &str) -> Entry {
        crate::entry::read_dir(dir, true)
            .unwrap()
            .into_iter()
            .find(|e| e.name == name)
            .unwrap()
    }

    #[test]
    fn text_binary_empty_and_folders() {
        let dir = scratch("kinds");
        fs::write(dir.join("a.txt"), "one\n\ttwo\r\n").unwrap();
        fs::write(dir.join("b.bin"), [1u8, 0, 2]).unwrap();
        fs::write(dir.join("c"), b"").unwrap();
        fs::create_dir_all(dir.join("d/sub")).unwrap();
        fs::write(dir.join("d/z.txt"), b"").unwrap();
        fs::write(dir.join("d/.hidden"), b"").unwrap();

        assert_eq!(
            load(&entry_for(&dir, "a.txt"), false),
            Preview::Text(vec!["one".to_string(), "    two".to_string()])
        );
        assert_eq!(load(&entry_for(&dir, "b.bin"), false), Preview::Binary);
        assert_eq!(load(&entry_for(&dir, "c"), false), Preview::Empty);
        match load(&entry_for(&dir, "d"), false) {
            Preview::Folder { entries, more } => {
                let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
                assert_eq!(names, ["sub", "z.txt"]);
                assert_eq!(more, 0);
            }
            other => panic!("expected a folder, got {other:?}"),
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
