//! File operations that can take a while (copy, move, trash, delete) run on
//! a worker thread so the ui keeps drawing. The worker reports progress over
//! a channel, and the main loop drains it every tick with `Job::poll`.
//!
//! One job at a time: lazyfm refuses to start another until it's done.

use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::fsops;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobKind {
    Copy,
    Move,
    Trash,
    Delete,
}

impl JobKind {
    pub fn doing(self) -> &'static str {
        match self {
            JobKind::Copy => "copying",
            JobKind::Move => "moving",
            JobKind::Trash => "moving to trash",
            JobKind::Delete => "deleting",
        }
    }

    pub fn done(self) -> &'static str {
        match self {
            JobKind::Copy => "copied",
            JobKind::Move => "moved",
            JobKind::Trash => "moved to trash",
            JobKind::Delete => "deleted",
        }
    }
}

/// One thing to do. For copy and move, `dst` is where it ends up.
#[derive(Clone, Debug)]
pub struct Item {
    pub src: PathBuf,
    pub dst: Option<PathBuf>,
}

enum Msg {
    /// bytes the whole job will write (0 when there's nothing to count).
    Total(u64),
    /// working on item `item`, `bytes` written so far.
    Progress {
        item: usize,
        bytes: u64,
    },
    Done(Finished),
}

/// What a job did, for the log.
pub struct Finished {
    pub kind: JobKind,
    /// where each item that worked ended up (dst for copy/move, src otherwise).
    pub done: Vec<PathBuf>,
    /// one line per item that failed.
    pub errors: Vec<String>,
}

pub struct Job {
    pub kind: JobKind,
    pub items: usize,
    pub item: usize,
    pub bytes: u64,
    pub total: u64,
    rx: Receiver<Msg>,
}

impl Job {
    pub fn start(kind: JobKind, items: Vec<Item>) -> Job {
        let (tx, rx) = mpsc::channel();
        let count = items.len();
        thread::spawn(move || work(kind, &items, &tx));
        Job {
            kind,
            items: count,
            item: 0,
            bytes: 0,
            total: 0,
            rx,
        }
    }

    /// Take in whatever the worker sent since last time. Returns the result
    /// once the job is over.
    pub fn poll(&mut self) -> Option<Finished> {
        loop {
            match self.rx.try_recv() {
                Ok(Msg::Total(total)) => self.total = total,
                Ok(Msg::Progress { item, bytes }) => {
                    self.item = item;
                    self.bytes = bytes;
                }
                Ok(Msg::Done(finished)) => return Some(finished),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    // the worker died without saying goodbye (it panicked).
                    return Some(Finished {
                        kind: self.kind,
                        done: Vec::new(),
                        errors: vec!["the worker thread crashed.".to_string()],
                    });
                }
            }
        }
    }

    /// Block until the job is over. For tests.
    #[cfg(test)]
    pub fn wait(mut self) -> Finished {
        loop {
            if let Some(f) = self.poll() {
                return f;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// How often the worker sends progress. Every chunk would flood the channel.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

fn work(kind: JobKind, items: &[Item], tx: &Sender<Msg>) {
    let total: u64 = match kind {
        JobKind::Copy => items.iter().map(|i| fsops::tree_size(&i.src)).sum(),
        // a move within one filesystem is just a rename. only moves across
        // filesystems copy bytes, so only those are worth counting.
        JobKind::Move => items
            .iter()
            .filter(|i| !same_filesystem(&i.src, i.dst.as_deref()))
            .map(|i| fsops::tree_size(&i.src))
            .sum(),
        JobKind::Trash | JobKind::Delete => 0,
    };
    let _ = tx.send(Msg::Total(total));

    let mut done = Vec::new();
    let mut errors = Vec::new();
    let mut bytes = 0u64;
    let mut last_sent = Instant::now();
    for (i, item) in items.iter().enumerate() {
        let _ = tx.send(Msg::Progress { item: i, bytes });
        let mut tick = |n: u64| {
            bytes += n;
            if last_sent.elapsed() >= PROGRESS_EVERY {
                last_sent = Instant::now();
                let _ = tx.send(Msg::Progress { item: i, bytes });
            }
        };
        let result = match (kind, &item.dst) {
            (JobKind::Copy, Some(dst)) => fsops::copy_path(&item.src, dst, &mut tick),
            (JobKind::Move, Some(dst)) => fsops::move_path(&item.src, dst, &mut tick),
            (JobKind::Trash, _) => trash::delete(&item.src).map_err(io::Error::other),
            (JobKind::Delete, _) => fsops::remove_path(&item.src),
            (JobKind::Copy | JobKind::Move, None) => {
                Err(io::Error::other("nowhere to put it (this is a bug)"))
            }
        };
        match result {
            Ok(()) => done.push(item.dst.clone().unwrap_or_else(|| item.src.clone())),
            Err(err) => errors.push(format!("{}: {err}", display_name(&item.src))),
        }
    }
    let _ = tx.send(Msg::Done(Finished { kind, done, errors }));
}

/// Whether `src` and the folder `dst` goes into are on the same filesystem.
fn same_filesystem(src: &Path, dst: Option<&Path>) -> bool {
    let dst_dir = dst.and_then(Path::parent);
    match (
        std::fs::symlink_metadata(src),
        dst_dir.map(std::fs::metadata),
    ) {
        (Ok(a), Some(Ok(b))) => a.dev() == b.dev(),
        _ => false,
    }
}

fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lazyfm-job-{name}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn copy_job_reports_bytes_and_where_things_went() {
        let dir = scratch("copy");
        fs::write(dir.join("a"), vec![7u8; 3000]).unwrap();
        fs::create_dir_all(dir.join("d")).unwrap();
        fs::write(dir.join("d/b"), vec![1u8; 500]).unwrap();
        let items = vec![
            Item {
                src: dir.join("a"),
                dst: Some(dir.join("a2")),
            },
            Item {
                src: dir.join("d"),
                dst: Some(dir.join("d2")),
            },
        ];
        let job = Job::start(JobKind::Copy, items);
        assert_eq!(job.items, 2);
        let finished = job.wait();
        assert!(finished.errors.is_empty(), "{:?}", finished.errors);
        assert_eq!(finished.done, vec![dir.join("a2"), dir.join("d2")]);
        assert_eq!(fs::read(dir.join("d2/b")).unwrap().len(), 500);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failures_are_reported_per_item_and_the_rest_still_runs() {
        let dir = scratch("partial");
        fs::write(dir.join("ok"), b"x").unwrap();
        let items = vec![
            Item {
                src: dir.join("missing"),
                dst: None,
            },
            Item {
                src: dir.join("ok"),
                dst: None,
            },
        ];
        let finished = Job::start(JobKind::Delete, items).wait();
        assert_eq!(finished.errors.len(), 1);
        assert!(finished.errors[0].starts_with("missing:"));
        assert!(!dir.join("ok").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_copy_cleans_up_its_half_copy() {
        let dir = scratch("halfcopy");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/a"), b"a").unwrap();
        let fifo = std::ffi::CString::new(dir.join("src/zz-pipe").to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) }, 0);
        let items = vec![Item {
            src: dir.join("src"),
            dst: Some(dir.join("dst")),
        }];
        let finished = Job::start(JobKind::Copy, items).wait();
        assert_eq!(finished.errors.len(), 1);
        assert!(!dir.join("dst").exists());
        assert!(dir.join("src/a").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
