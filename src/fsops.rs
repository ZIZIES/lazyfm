//! Filesystem operations the file menu needs: paste targets, recursive copy,
//! move (with a cross-device fallback), and remove.
//!
//! None of these ever overwrite something that already exists: copies open
//! their destination with `create_new`, and moves check first.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Copy buffer size. Big enough to keep the disk busy, small enough that the
/// progress callback fires often on large files.
const CHUNK: usize = 1 << 20;

/// True if anything exists at `path`. Does not follow symlinks, so a dangling
/// link still counts as taken (`Path::exists` would say false and let us
/// write through it).
pub fn taken(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// True if `a` and `b` are the same file on disk (same device and inode).
pub fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// A destination path in `dir` based on `name` that does not exist yet.
/// Collisions become "name (2).ext", "name (3).ext", ...
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !taken(&first) {
        return first;
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map_or_else(|| name.to_string(), |s| s.to_string_lossy().to_string());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for n in 2..10_000 {
        let candidate = dir.join(format!("{stem} ({n}){ext}"));
        if !taken(&candidate) {
            return candidate;
        }
    }
    // every name is taken. returning `first` is safe: it exists, so the copy
    // or move fails with "already exists" instead of overwriting it.
    first
}

/// True when `dir` is the folder `src` itself or anywhere inside it. Pasting
/// `src` there would copy the folder into its own copy, over and over, until
/// the path gets too long. Symlinks are copied as links, so they never count.
pub fn is_inside(dir: &Path, src: &Path) -> bool {
    let src_is_real_dir = fs::symlink_metadata(src).is_ok_and(|m| m.is_dir());
    if !src_is_real_dir {
        return false;
    }
    match (dir.canonicalize(), src.canonicalize()) {
        (Ok(dir), Ok(src)) => dir.starts_with(src),
        _ => false,
    }
}

/// Total bytes of regular files under `path` (symlinks not followed). Used to
/// turn copied bytes into a percentage. Unreadable bits just count as 0.
pub fn tree_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_dir() {
        fs::read_dir(path)
            .map(|rd| rd.flatten().map(|e| tree_size(&e.path())).sum())
            .unwrap_or(0)
    } else if meta.is_file() {
        meta.len()
    } else {
        0
    }
}

/// Copy a file, symlink, or directory tree. `tick` gets called with the
/// number of bytes written after every chunk.
///
/// If the copy fails partway, the half-made copy at `dst` is removed, so a
/// failure doesn't leave a truncated file that looks like the real thing.
/// The one exception is "already exists": then `dst` was never ours.
pub fn copy_path(src: &Path, dst: &Path, tick: &mut dyn FnMut(u64)) -> io::Result<()> {
    let mut buf = vec![0u8; CHUNK];
    let result = copy_rec(src, dst, &mut buf, tick);
    if let Err(err) = &result
        && err.kind() != io::ErrorKind::AlreadyExists
        && taken(dst)
    {
        let _ = remove_path(dst);
    }
    result
}

fn copy_rec(src: &Path, dst: &Path, buf: &mut [u8], tick: &mut dyn FnMut(u64)) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    let ft = meta.file_type();
    if ft.is_dir() {
        fs::create_dir(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_rec(&entry.path(), &dst.join(entry.file_name()), buf, tick)?;
        }
        // after the contents: a read-only source dir would otherwise stop us
        // from creating anything inside the copy.
        fs::set_permissions(dst, meta.permissions())
    } else if ft.is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(src)?, dst)
    } else if ft.is_file() {
        copy_file(src, dst, &meta, buf, tick)
    } else {
        // fifos, sockets, devices: "copying" a fifo means reading it, which
        // blocks until something writes to it. refuse instead of hanging.
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("{} is a special file (fifo/socket/device)", src.display()),
        ))
    }
}

fn copy_file(
    src: &Path,
    dst: &Path,
    meta: &fs::Metadata,
    buf: &mut [u8],
    tick: &mut dyn FnMut(u64),
) -> io::Result<()> {
    let mut from = fs::File::open(src)?;
    let mut to = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)?;
    loop {
        let n = match from.read(buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        to.write_all(&buf[..n])?;
        tick(n as u64);
    }
    to.set_permissions(meta.permissions())
}

/// Rename `src` to `dst`. Only when that fails because the two are on
/// different filesystems (EXDEV) does it fall back to copy + remove. Any
/// other error (permissions, missing source, ...) is returned as-is: blindly
/// copying and deleting on every error is how files get lost.
pub fn move_path(src: &Path, dst: &Path, tick: &mut dyn FnMut(u64)) -> io::Result<()> {
    if taken(dst) {
        // rename(2) silently replaces files, so check first.
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", dst.display()),
        ));
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            copy_path(src, dst, tick)?;
            remove_path(src)
        }
        Err(e) => Err(e),
    }
}

/// Remove a file, symlink, or directory tree.
pub fn remove_path(src: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.is_dir() {
        fs::remove_dir_all(src)
    } else {
        fs::remove_file(src)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lazyfm-test-{name}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn no_tick() -> impl FnMut(u64) {
        |_| {}
    }

    #[test]
    fn unique_path_avoids_collisions() {
        let dir = scratch("unique");
        fs::write(dir.join("a.txt"), b"one").unwrap();
        fs::write(dir.join("a (2).txt"), b"two").unwrap();
        assert_eq!(unique_path(&dir, "a.txt"), dir.join("a (3).txt"));
        assert_eq!(unique_path(&dir, "b.txt"), dir.join("b.txt"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unique_path_treats_dangling_symlinks_as_taken() {
        let dir = scratch("dangling");
        std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("a.txt")).unwrap();
        assert_eq!(unique_path(&dir, "a.txt"), dir.join("a (2).txt"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copy_moves_a_directory_tree() {
        let dir = scratch("copy");
        let src = dir.join("src");
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::write(src.join("nested/file.txt"), b"hi").unwrap();
        let dst = dir.join("dst");
        let mut total = 0;
        copy_path(&src, &dst, &mut |n| total += n).unwrap();
        assert_eq!(fs::read(dst.join("nested/file.txt")).unwrap(), b"hi");
        assert_eq!(total, 2);
        assert_eq!(tree_size(&src), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copy_never_overwrites() {
        let dir = scratch("noclobber");
        fs::write(dir.join("a"), b"new").unwrap();
        fs::write(dir.join("b"), b"keep").unwrap();
        assert!(copy_path(&dir.join("a"), &dir.join("b"), &mut no_tick()).is_err());
        assert_eq!(fs::read(dir.join("b")).unwrap(), b"keep");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copy_refuses_fifos_instead_of_hanging() {
        let dir = scratch("fifo");
        let fifo = std::ffi::CString::new(dir.join("p").to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) }, 0);
        let err = copy_path(&dir.join("p"), &dir.join("q"), &mut no_tick()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Unsupported);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn move_then_remove_leaves_nothing_behind() {
        let dir = scratch("move");
        let src = dir.join("one.txt");
        fs::write(&src, b"data").unwrap();
        let dst = dir.join("two.txt");
        move_path(&src, &dst, &mut no_tick()).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), b"data");
        remove_path(&dst).unwrap();
        assert!(!dst.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn move_never_overwrites_and_never_falls_back_on_other_errors() {
        let dir = scratch("move-safe");
        fs::write(dir.join("a"), b"a").unwrap();
        fs::write(dir.join("b"), b"b").unwrap();
        assert!(move_path(&dir.join("a"), &dir.join("b"), &mut no_tick()).is_err());
        assert_eq!(fs::read(dir.join("b")).unwrap(), b"b");
        assert_eq!(fs::read(dir.join("a")).unwrap(), b"a");

        // moving a folder into itself: rename gives EINVAL, which must stay an
        // error instead of turning into an endless copy.
        fs::create_dir_all(dir.join("d/inner")).unwrap();
        let err = move_path(&dir.join("d"), &dir.join("d/inner/d"), &mut no_tick());
        assert!(err.is_err());
        assert!(!dir.join("d/inner/d").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn is_inside_catches_a_folder_pasted_into_itself() {
        let dir = scratch("inside");
        fs::create_dir_all(dir.join("d/sub")).unwrap();
        fs::write(dir.join("f"), b"").unwrap();
        assert!(is_inside(&dir.join("d"), &dir.join("d")));
        assert!(is_inside(&dir.join("d/sub"), &dir.join("d")));
        assert!(!is_inside(&dir, &dir.join("d")));
        assert!(!is_inside(&dir, &dir.join("f")));
        // a symlink to d is copied as a link, so pasting it inside d is fine.
        std::os::unix::fs::symlink(dir.join("d"), dir.join("link")).unwrap();
        assert!(!is_inside(&dir.join("d"), &dir.join("link")));
        fs::remove_dir_all(&dir).unwrap();
    }
}
