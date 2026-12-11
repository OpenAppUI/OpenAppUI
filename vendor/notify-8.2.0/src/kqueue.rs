//! Watcher implementation for the kqueue API
//!
//! The kqueue() system call provides a generic method of notifying the user
//! when an event happens or a condition holds, based on the results of small
//! pieces of kernel code termed filters.

use super::event::*;
use super::{Config, Error, EventHandler, RecursiveMode, Result, Watcher};
use crate::{unbounded, Receiver, Sender};
use kqueue::{EventData, EventFilter, FilterFlag, Ident};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::metadata;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use walkdir::WalkDir;

const KQUEUE: mio::Token = mio::Token(0);
const MESSAGE: mio::Token = mio::Token(1);

// The EventLoop will set up a mio::Poll and use it to wait for the following:
//
// -  messages telling it what to do
//
// -  events telling it that something has happened on one of the watched files.
struct EventLoop {
    running: bool,
    poll: mio::Poll,
    event_loop_waker: Arc<mio::Waker>,
    event_loop_tx: Sender<EventLoopMsg>,
    event_loop_rx: Receiver<EventLoopMsg>,
    kqueue: kqueue::Watcher,
    event_handler: Box<dyn EventHandler>,
    watches: HashMap<PathBuf, WatchState>,
    follow_symlinks: bool,
}

// Explicit root intent and derived directory membership stay in the existing
// backend registry. Non-recursive roots need vnode subscriptions to their direct
// files: NOTE_WRITE on the directory itself only reports namespace changes.
struct WatchState {
    root_mode: Option<bool>,
    recursive: bool,
    children: Option<HashSet<PathBuf>>,
}

/// Watcher implementation based on inotify
#[derive(Debug)]
pub struct KqueueWatcher {
    channel: Sender<EventLoopMsg>,
    waker: Arc<mio::Waker>,
}

enum EventLoopMsg {
    AddWatch(PathBuf, RecursiveMode, Sender<Result<()>>),
    RemoveWatch(PathBuf, Sender<Result<()>>),
    Shutdown,
}

impl EventLoop {
    pub fn new(
        kqueue: kqueue::Watcher,
        event_handler: Box<dyn EventHandler>,
        follow_symlinks: bool,
    ) -> Result<Self> {
        let (event_loop_tx, event_loop_rx) = unbounded::<EventLoopMsg>();
        let poll = mio::Poll::new()?;

        let event_loop_waker = Arc::new(mio::Waker::new(poll.registry(), MESSAGE)?);

        let kqueue_fd = kqueue.as_raw_fd();
        let mut evented_kqueue = mio::unix::SourceFd(&kqueue_fd);
        poll.registry()
            .register(&mut evented_kqueue, KQUEUE, mio::Interest::READABLE)?;

        let event_loop = EventLoop {
            running: true,
            poll,
            event_loop_waker,
            event_loop_tx,
            event_loop_rx,
            kqueue,
            event_handler,
            watches: HashMap::new(),
            follow_symlinks,
        };
        Ok(event_loop)
    }

    // Run the event loop.
    pub fn run(self) {
        let _ = thread::Builder::new()
            .name("notify-rs kqueue loop".to_string())
            .spawn(|| self.event_loop_thread());
    }

    fn event_loop_thread(mut self) {
        let mut events = mio::Events::with_capacity(16);
        loop {
            // Wait for something to happen.
            match self.poll.poll(&mut events, None) {
                Err(ref e) if matches!(e.kind(), std::io::ErrorKind::Interrupted) => {
                    // System call was interrupted, we will retry
                    // TODO: Not covered by tests (to reproduce likely need to setup signal handlers)
                }
                Err(e) => panic!("poll failed: {}", e),
                Ok(()) => {}
            }

            // Process whatever happened.
            for event in &events {
                self.handle_event(event);
            }

            // Stop, if we're done.
            if !self.running {
                break;
            }
        }
    }

    // Handle a single event.
    fn handle_event(&mut self, event: &mio::event::Event) {
        match event.token() {
            MESSAGE => {
                // The channel is readable - handle messages.
                self.handle_messages()
            }
            KQUEUE => {
                // inotify has something to tell us.
                self.handle_kqueue()
            }
            _ => unreachable!(),
        }
    }

    fn handle_messages(&mut self) {
        while let Ok(msg) = self.event_loop_rx.try_recv() {
            match msg {
                EventLoopMsg::AddWatch(path, recursive_mode, tx) => {
                    let _ = tx.send(self.add_watch(path, recursive_mode.is_recursive(), true));
                }
                EventLoopMsg::RemoveWatch(path, tx) => {
                    let _ = tx.send(self.remove_watch(path, false));
                }
                EventLoopMsg::Shutdown => {
                    self.running = false;
                    break;
                }
            }
        }
    }

    fn handle_kqueue(&mut self) {
        let mut refresh_dirs = HashSet::new();
        let mut remove_watches = HashSet::new();
        let mut pending: Vec<Result<Event>> = Vec::new();
        while let Some(event) = self.kqueue.poll(None) {
            let kqueue::Event {
                data: EventData::Vnode(data),
                ident: Ident::Filename(_, path),
            } = event
            else {
                unreachable!("only vnode filters are registered")
            };
            let path = PathBuf::from(path);
            let is_directory = self
                .watches
                .get(&path)
                .is_some_and(|watch| watch.children.is_some());
            let kind = match data {
                kqueue::Vnode::Delete | kqueue::Vnode::Revoke => {
                    remove_watches.insert(path.clone());
                    if let Some(parent) = path.parent() {
                        refresh_dirs.insert(parent.to_owned());
                    }
                    Some(EventKind::Remove(RemoveKind::Any))
                }
                kqueue::Vnode::Rename => {
                    remove_watches.insert(path.clone());
                    if let Some(parent) = path.parent() {
                        refresh_dirs.insert(parent.to_owned());
                    }
                    Some(EventKind::Modify(ModifyKind::Name(RenameMode::Any)))
                }
                kqueue::Vnode::Write | kqueue::Vnode::Link if is_directory => {
                    refresh_dirs.insert(path.clone());
                    None
                }
                kqueue::Vnode::Write => Some(EventKind::Modify(ModifyKind::Data(DataChange::Any))),
                kqueue::Vnode::Extend | kqueue::Vnode::Truncate => {
                    Some(EventKind::Modify(ModifyKind::Data(DataChange::Size)))
                }
                kqueue::Vnode::Attrib => {
                    Some(EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)))
                }
                kqueue::Vnode::Link => Some(EventKind::Modify(ModifyKind::Any)),
                #[allow(unreachable_patterns)]
                _ => Some(EventKind::Other),
            };
            if let Some(kind) = kind {
                pending.push(Ok(Event::new(kind).add_path(path)));
            }
        }
        // Retire the old inode first. A replacement may already occupy the same
        // pathname; scanning before retirement would mistake its stale watch for
        // a live subscription and miss every later in-place save.
        for path in remove_watches {
            if let Err(error) = self.remove_watch(path, true) {
                pending.push(Err(error));
            }
        }
        for directory in refresh_dirs {
            match self.refresh_directory(&directory) {
                Ok(events) => pending.extend(events.into_iter().map(Ok)),
                Err(error) => pending.push(Err(error)),
            }
        }
        // Callers can write again from their handler. Finish all registrations
        // before publishing the event that announces a new/replaced path.
        for event in pending {
            self.event_handler.handle_event(event);
        }
    }

    fn refresh_directory(&mut self, directory: &Path) -> Result<Vec<Event>> {
        let Some(watch) = self.watches.get(directory) else {
            return Ok(Vec::new());
        };
        let Some(previous) = watch.children.clone() else {
            return Ok(Vec::new());
        };
        let recursive = watch.recursive;
        let current = std::fs::read_dir(directory)
            .map_err(Error::io)?
            .map(|entry| entry.map(|value| value.path()))
            .collect::<std::io::Result<HashSet<_>>>()
            .map_err(Error::io)?;
        let mut events = Vec::new();
        for path in previous.difference(&current) {
            if self.watches.contains_key(path) {
                self.remove_watch(path.clone(), true)?;
            }
            events.push(Event::new(EventKind::Remove(RemoveKind::Any)).add_path(path.clone()));
        }
        for path in &current {
            let is_directory = match metadata(path) {
                Ok(metadata) => metadata.is_dir(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(Error::io(error).add_path(path.clone())),
            };
            let needs_subscription = !is_directory || recursive;
            let untracked = needs_subscription && !self.watches.contains_key(path);
            if untracked {
                if let Err(error) = self.add_watch(path.clone(), recursive, false) {
                    if matches!(&error.kind, super::ErrorKind::Io(io) if io.kind() == std::io::ErrorKind::NotFound)
                    {
                        continue;
                    }
                    return Err(error);
                }
            }
            if !previous.contains(path) || untracked {
                let kind = if is_directory {
                    CreateKind::Folder
                } else {
                    CreateKind::File
                };
                events.push(Event::new(EventKind::Create(kind)).add_path(path.clone()));
            }
        }
        if let Some(watch) = self.watches.get_mut(directory) {
            watch.children = Some(current);
        }
        Ok(events)
    }

    fn add_watch(&mut self, path: PathBuf, is_recursive: bool, explicit: bool) -> Result<()> {
        let is_directory = metadata(&path).map_err(Error::io)?.is_dir();
        if !is_directory {
            self.add_single_watch(path, is_recursive, explicit)?;
        } else {
            let depth = if is_recursive { usize::MAX } else { 1 };
            for entry in WalkDir::new(&path)
                .max_depth(depth)
                .follow_links(self.follow_symlinks)
            {
                let entry = entry.map_err(map_walkdir_error)?;
                // Nonrecursive roots observe child-directory creation/removal
                // through the parent's membership diff, never their contents.
                if !is_recursive && entry.depth() > 0 && entry.file_type().is_dir() {
                    continue;
                }
                let is_root = entry.depth() == 0 && explicit;
                self.add_single_watch(entry.into_path(), is_recursive, is_root)?;
            }
        }
        self.kqueue.watch()?;
        Ok(())
    }

    /// Adds a single watch to the kqueue.
    ///
    /// The caller of this function must call `self.kqueue.watch()` afterwards to register the new watch.
    fn add_single_watch(
        &mut self,
        path: PathBuf,
        is_recursive: bool,
        explicit: bool,
    ) -> Result<()> {
        let event_filter = EventFilter::EVFILT_VNODE;
        let filter_flags = FilterFlag::NOTE_DELETE
            | FilterFlag::NOTE_WRITE
            | FilterFlag::NOTE_EXTEND
            | FilterFlag::NOTE_ATTRIB
            | FilterFlag::NOTE_LINK
            | FilterFlag::NOTE_RENAME
            | FilterFlag::NOTE_REVOKE;

        log::trace!("adding kqueue watch: {}", path.display());

        self.kqueue
            .add_filename(&path, event_filter, filter_flags)
            .map_err(|e| Error::io(e).add_path(path.clone()))?;
        let children = if metadata(&path).map_err(Error::io)?.is_dir() {
            Some(
                std::fs::read_dir(&path)
                    .map_err(Error::io)?
                    .map(|entry| entry.map(|value| value.path()))
                    .collect::<std::io::Result<HashSet<_>>>()
                    .map_err(Error::io)?,
            )
        } else {
            None
        };
        let previous = self.watches.remove(&path);
        let root_mode = if explicit {
            Some(is_recursive)
        } else {
            previous.as_ref().and_then(|watch| watch.root_mode)
        };
        let recursive = is_recursive || previous.as_ref().is_some_and(|watch| watch.recursive);
        self.watches.insert(
            path,
            WatchState {
                root_mode,
                recursive,
                children,
            },
        );

        Ok(())
    }

    fn remove_watch(&mut self, path: PathBuf, physical_retirement: bool) -> Result<()> {
        let Some(watch) = self.watches.get_mut(&path) else {
            // A physical retirement of a path that is no longer registered was
            // already retired: a membership refresh or an ancestor's retirement
            // got there first while this vnode event was still queued. Nothing
            // is left to remove, and it is not a watcher error. An explicit
            // unwatch of an unknown path still reports WatchNotFound.
            return if physical_retirement {
                Ok(())
            } else {
                Err(Error::watch_not_found())
            };
        };
        if !physical_retirement {
            if watch.root_mode.take().is_none() {
                return Err(Error::watch_not_found());
            }
        }
        // Use the registered paths, not WalkDir: a deleted/renamed tree no
        // longer exists at its old pathname, but its descriptors still do.
        let removals: Vec<_> = self
            .watches
            .iter()
            .filter_map(|(candidate, state)| {
                let remove = if physical_retirement {
                    candidate.starts_with(&path)
                } else {
                    !self.watches.iter().any(|(root, owner)| {
                        owner.root_mode.is_some_and(|recursive| {
                            candidate == root
                                || owner.children.is_some()
                                    && (recursive && candidate.starts_with(root)
                                        || candidate.parent() == Some(root.as_path())
                                            && state.children.is_none())
                        })
                    })
                };
                remove.then(|| candidate.clone())
            })
            .collect();
        for candidate in removals {
            self.kqueue
                .remove_filename(&candidate, EventFilter::EVFILT_VNODE)
                .map_err(|error| Error::io(error).add_path(candidate.clone()))?;
            self.watches.remove(&candidate);
        }
        let recursion: Vec<_> = self
            .watches
            .keys()
            .map(|candidate| {
                let recursive = self.watches.iter().any(|(root, owner)| {
                    owner.root_mode == Some(true) && candidate.starts_with(root)
                });
                (candidate.clone(), recursive)
            })
            .collect();
        for (candidate, recursive) in recursion {
            if let Some(state) = self.watches.get_mut(&candidate) {
                state.recursive = recursive;
            }
        }
        self.kqueue.watch()?;
        Ok(())
    }
}

fn map_walkdir_error(e: walkdir::Error) -> Error {
    if e.io_error().is_some() {
        // save to unwrap otherwise we whouldn't be in this branch
        Error::io(e.into_io_error().unwrap())
    } else {
        Error::generic(&e.to_string())
    }
}

impl KqueueWatcher {
    fn from_event_handler(
        event_handler: Box<dyn EventHandler>,
        follow_symlinks: bool,
    ) -> Result<Self> {
        let kqueue = kqueue::Watcher::new()?;
        let event_loop = EventLoop::new(kqueue, event_handler, follow_symlinks)?;
        let channel = event_loop.event_loop_tx.clone();
        let waker = event_loop.event_loop_waker.clone();
        event_loop.run();
        Ok(KqueueWatcher { channel, waker })
    }

    fn watch_inner(&mut self, path: &Path, recursive_mode: RecursiveMode) -> Result<()> {
        let pb = if path.is_absolute() {
            path.to_owned()
        } else {
            let p = env::current_dir().map_err(Error::io)?;
            p.join(path)
        };
        let (tx, rx) = unbounded();
        let msg = EventLoopMsg::AddWatch(pb, recursive_mode, tx);

        self.channel
            .send(msg)
            .map_err(|e| Error::generic(&e.to_string()))?;
        self.waker
            .wake()
            .map_err(|e| Error::generic(&e.to_string()))?;
        rx.recv()
            .unwrap()
            .map_err(|e| Error::generic(&e.to_string()))
    }

    fn unwatch_inner(&mut self, path: &Path) -> Result<()> {
        let pb = if path.is_absolute() {
            path.to_owned()
        } else {
            let p = env::current_dir().map_err(Error::io)?;
            p.join(path)
        };
        let (tx, rx) = unbounded();
        let msg = EventLoopMsg::RemoveWatch(pb, tx);

        self.channel
            .send(msg)
            .map_err(|e| Error::generic(&e.to_string()))?;
        self.waker
            .wake()
            .map_err(|e| Error::generic(&e.to_string()))?;
        rx.recv()
            .unwrap()
            .map_err(|e| Error::generic(&e.to_string()))
    }
}

impl Watcher for KqueueWatcher {
    /// Create a new watcher.
    fn new<F: EventHandler>(event_handler: F, config: Config) -> Result<Self> {
        Self::from_event_handler(Box::new(event_handler), config.follow_symlinks())
    }

    fn watch(&mut self, path: &Path, recursive_mode: RecursiveMode) -> Result<()> {
        self.watch_inner(path, recursive_mode)
    }

    fn unwatch(&mut self, path: &Path) -> Result<()> {
        self.unwatch_inner(path)
    }

    fn kind() -> crate::WatcherKind {
        crate::WatcherKind::Kqueue
    }
}

impl Drop for KqueueWatcher {
    fn drop(&mut self) {
        // we expect the event loop to live => unwrap must not panic
        self.channel.send(EventLoopMsg::Shutdown).unwrap();
        self.waker.wake().unwrap();
    }
}

mod tests {
    use super::{Config, KqueueWatcher, RecursiveMode};
    use crate::Watcher;
    use std::error::Error;
    use std::path::PathBuf;
    use std::result::Result;

    #[test]
    fn test_remove_recursive() -> Result<(), Box<dyn Error>> {
        let path = PathBuf::from("src");

        let mut watcher = KqueueWatcher::new(|event| println!("{:?}", event), Config::default())?;
        watcher.watch(&path, RecursiveMode::Recursive)?;
        let result = watcher.unwatch(&path);
        assert!(
            result.is_ok(),
            "unwatch yielded error: {}",
            result.unwrap_err()
        );
        Ok(())
    }
}
