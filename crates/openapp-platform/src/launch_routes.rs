//! Main-thread inbound launch routes. Cold deliveries remain FIFO-buffered until
//! a typed Event is bound AND its listener is live. Event::fire does not retain
//! payloads for future subscribers; binding must precede draining.
//! Cross-thread producers hop to the app thread before pushing here.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;

use openapp_signals::Event;
use url::Url;

/// Internal cold-start buffering shared by both typed launch routes.
pub(crate) struct LaunchRoute<T: Send + 'static> {
    event: Option<Event<T>>,
    queue: VecDeque<T>,
}
impl<T: Send + 'static> Default for LaunchRoute<T> {
    fn default() -> Self {
        Self {
            event: None,
            queue: VecDeque::new(),
        }
    }
}
impl<T: Send + 'static> LaunchRoute<T> {
    fn push(&mut self, value: T) {
        self.queue.push_back(value);
        self.drain();
    }
    fn bind(&mut self, event: Event<T>) {
        self.event = Some(event);
        self.drain();
    }
    fn drain(&mut self) {
        let Some(event) = self
            .event
            .as_ref()
            .filter(|event| event.subscriber_count() > 0)
        else {
            return;
        };
        for value in self.queue.drain(..) {
            event.fire(value);
        }
    }
    #[cfg(any(test, feature = "__test-support"))]
    fn queued(&self) -> usize {
        self.queue.len()
    }
    #[cfg(test)]
    fn is_bound(&self) -> bool {
        self.event.is_some()
    }
}

thread_local! {
    static DEEP_LINK: RefCell<LaunchRoute<Url>> = RefCell::new(LaunchRoute::default());
    static OPEN_DOCUMENTS: RefCell<LaunchRoute<Vec<PathBuf>>> = RefCell::new(LaunchRoute::default());
}

/// Parse a full argv (including argv\[0\]) into deep links and documents.
///
/// Every URL with a scheme other than `file:` is a deep link, whatever its
/// scheme and whether or not this process registered it: an app registers its
/// scheme with the OS at install time as often as at run time, so the launch
/// arguments are the only record the app gets, and the app filters by scheme.
/// A `file:` URL, an absolute path and an existing relative path are documents.
/// An existing file whose name reads as a URL (`Meeting: notes.txt`) is a
/// document too, unless the argument has a URL's `://`.
/// Flags are ignored before `--`.
pub fn scan_launch_args(
    args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
) -> (Vec<Url>, Vec<PathBuf>) {
    scan_launch_args_for_platform(openapp_geo::Platform::current(), args)
}

fn drive_prefix(arg: &std::ffi::OsStr) -> bool {
    let bytes = arg.as_encoded_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}
fn absolute_arg(platform: openapp_geo::Platform, arg: &std::ffi::OsStr) -> bool {
    let bytes = arg.as_encoded_bytes();
    if platform == openapp_geo::Platform::Windows {
        (drive_prefix(arg) && bytes.get(2).is_some_and(|b| matches!(b, b'/' | b'\\')))
            || bytes.starts_with(b"\\\\")
            || bytes.starts_with(b"//")
    } else {
        bytes.starts_with(b"/")
    }
}
/// Whether `arg` names a link. A file name may contain a colon, which makes a
/// name such as `Meeting: notes.txt` parse as a URL of the scheme `meeting`: an
/// existing file wins over that reading.
fn link_arg(arg: &str, path: &std::path::Path) -> Option<Url> {
    let url = Url::parse(arg).ok()?;
    (arg.contains("://") || url.scheme() == "file" || !path.exists()).then_some(url)
}
fn windows_path_arg(platform: openapp_geo::Platform, arg: &std::ffi::OsStr) -> bool {
    platform == openapp_geo::Platform::Windows
        && (drive_prefix(arg) || arg.as_encoded_bytes().starts_with(b"\\"))
}

/// Parse full argv with an injected platform's path grammar
/// ([`scan_launch_args`] for the running host). Windows drive/UNC paths take
/// precedence over URL syntax: a drive-relative argument (`C:notes.txt`) is
/// never a deep link with scheme `c`. File existence and file-URI conversion
/// use the executing host's filesystem.
pub fn scan_launch_args_for_platform(
    platform: openapp_geo::Platform,
    args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
) -> (Vec<Url>, Vec<PathBuf>) {
    let mut links = Vec::new();
    let mut docs = Vec::new();
    let mut positional = false;
    for arg in args.into_iter().skip(1) {
        let arg = arg.as_ref();
        if arg == "--" && !positional {
            positional = true;
            continue;
        }
        if !positional && arg.to_string_lossy().starts_with('-') {
            continue;
        }
        let path = PathBuf::from(arg);
        if absolute_arg(platform, arg) {
            docs.push(path);
            continue;
        }
        if windows_path_arg(platform, arg) {
            if path.exists() {
                if let Ok(absolute) = std::path::absolute(path) {
                    docs.push(absolute);
                }
            }
            continue;
        }
        if let Some(text) = arg.to_str() {
            if let Some(url) = link_arg(text, &path) {
                if url.scheme() == "file" {
                    if let Ok(path) = url.to_file_path() {
                        docs.push(path);
                    }
                } else {
                    links.push(url);
                }
                continue;
            }
        }
        if path.exists() {
            if let Ok(current) = std::env::current_dir() {
                docs.push(current.join(path));
            }
        }
    }
    (links, docs)
}

/// Resolve existing relative document arguments in the secondary's working
/// directory before forwarding full argv. Preserve `argv[0]`, flags, `--`, URLs
/// and order. Windows drive-relative paths use the native drive cwd without
/// introducing canonicalize's verbatim prefix or resolving symlinks.
pub fn normalize_launch_args(
    platform: openapp_geo::Platform,
    args: &[String],
) -> Result<Vec<String>, crate::PlatformError> {
    let error = |message: String| crate::PlatformError::FileSystem {
        operation: "single_instance_forward",
        message,
    };
    let mut argv = args.to_vec();
    let mut positional = false;
    for arg in argv.iter_mut().skip(1) {
        if arg == "--" && !positional {
            positional = true;
            continue;
        }
        if !positional && arg.starts_with('-') {
            continue;
        }
        let path = std::path::Path::new(arg.as_str());
        if !absolute_arg(platform, path.as_os_str())
            && (windows_path_arg(platform, path.as_os_str()) || link_arg(arg, path).is_none())
            && path.exists()
        {
            let absolute = if platform == openapp_geo::Platform::Windows {
                std::path::absolute(path).map_err(|e| error(e.to_string()))?
            } else {
                std::env::current_dir()
                    .map_err(|e| error(e.to_string()))?
                    .join(path)
            };
            *arg = absolute
                .into_os_string()
                .into_string()
                .map_err(|_| error("document path is not UTF-8".into()))?;
        }
    }
    Ok(argv)
}

/// Feed cold or warm full argv through [`scan_launch_args`] into the routes.
pub fn push_launch_args(args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>) {
    let (links, docs) = scan_launch_args(args);
    for link in links {
        push_deep_link(link);
    }
    if !docs.is_empty() {
        push_open_documents(docs);
    }
}

/// Route one inbound deep link to the registered sink, or buffer it until a
/// sink exists. Producers call this once per URL.
#[cfg_attr(debug_assertions, inline(never))]
pub fn push_deep_link(url: Url) {
    DEEP_LINK.with(|route| route.borrow_mut().push(url));
    // Native Apple Events can arrive while winit is parked. Enqueue first,
    // then wake it so the typed Event dispatcher gets a reactive flush.
    crate::wake_event_loop();
}

/// Route one inbound open-documents event (the whole list is ONE delivery,
/// preserving the event boundary) to the sink, or buffer it.
#[cfg_attr(debug_assertions, inline(never))]
pub fn push_open_documents(docs: Vec<PathBuf>) {
    OPEN_DOCUMENTS.with(|route| route.borrow_mut().push(docs));
    // Queueing a typed Event alone does not unpark a native event loop.
    // Wake after releasing the route borrow; an absent loop is a no-op.
    crate::wake_event_loop();
}

/// Bind the app's deep-link Event, retaining cold payloads until it has listeners.
#[cfg_attr(debug_assertions, inline(never))]
pub fn bind_deep_links(event: Event<Url>) {
    DEEP_LINK.with(|route| route.borrow_mut().bind(event));
}
/// Bind the internal document Event after the downstream app listener is ready.
/// Each Vec is one occurrence; buffering never flattens adjacent events.
#[cfg_attr(debug_assertions, inline(never))]
pub fn bind_opened_documents(event: Event<Vec<PathBuf>>) {
    OPEN_DOCUMENTS.with(|route| route.borrow_mut().bind(event));
}
/// Drain newly subscribed routes on the app thread, before the reactive flush.
#[cfg_attr(debug_assertions, inline(never))]
pub fn drain_launch_events() {
    DEEP_LINK.with(|route| route.borrow_mut().drain());
    OPEN_DOCUMENTS.with(|route| route.borrow_mut().drain());
}

/// Deliveries waiting on each route (`deep_link`, `open_documents`) — the
/// observable a witness pins before a sink exists.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn queued_for_test_support() -> (usize, usize) {
    (
        DEEP_LINK.with(|r| r.borrow().queued()),
        OPEN_DOCUMENTS.with(|r| r.borrow().queued()),
    )
}

/// Clear both routes (Event + queue) on the calling thread, so tests that
/// share a thread start from a cold state.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn reset_for_test_support() {
    DEEP_LINK.with(|r| *r.borrow_mut() = LaunchRoute::default());
    OPEN_DOCUMENTS.with(|r| *r.borrow_mut() = LaunchRoute::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn launch_scanner_delivers_every_url_and_preserves_documents() {
        let first = std::env::temp_dir().join("u4-scanner-a.txt");
        let (links, docs) = scan_launch_args(vec![
            "app".into(),
            "myapp://x/1".into(),
            first.to_string_lossy().into_owned(),
            "--flag".into(),
            "other://y".into(),
        ]);
        assert_eq!(
            links,
            [
                Url::parse("myapp://x/1").unwrap(),
                Url::parse("other://y").unwrap()
            ]
        );
        assert_eq!(docs, [first]);
        let second = std::env::temp_dir().join("u4-scanner-b c.txt");
        let flag = std::env::temp_dir().join("-u4-scanner-flag");
        let (links, docs) = scan_launch_args(vec![
            "app".into(),
            Url::from_file_path(&second).unwrap().to_string(),
            "--".into(),
            flag.to_string_lossy().into_owned(),
        ]);
        assert!(links.is_empty());
        assert_eq!(docs, [second, flag]);
    }

    #[cfg(unix)]
    #[test]
    fn an_existing_file_with_a_colon_in_its_name_is_a_document() {
        // Runs in the crate's own folder, so the file is created and removed there.
        struct Removed(PathBuf);
        impl Drop for Removed {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let name = format!("Meeting{}: notes.txt", std::process::id());
        let file = Removed(std::env::current_dir().unwrap().join(&name));
        std::fs::write(&file.0, "agenda").unwrap();

        let (links, docs) = scan_launch_args(["app", name.as_str(), "mailto:a@example.com"]);
        assert_eq!(docs, std::slice::from_ref(&file.0));
        assert_eq!(links, [Url::parse("mailto:a@example.com").unwrap()]);

        let argv = ["app".to_owned(), name, "myapp://open/1".to_owned()];
        let sent = normalize_launch_args(openapp_geo::Platform::current(), &argv).unwrap();
        assert_eq!(sent[1], file.0.to_str().unwrap());
        assert_eq!(sent[2], "myapp://open/1");
    }

    #[test]
    fn queue_buffers_then_drains_in_order_one_per_call() {
        openapp_test_worker::on_main(|| {
            let mut route: LaunchRoute<Url> = LaunchRoute::default();
            route.push(Url::parse("myapp://a/1").unwrap());
            route.push(Url::parse("myapp://b/2").unwrap());
            route.push(Url::parse("myapp://c/3").unwrap());
            assert_eq!(route.queued(), 3);
            assert!(!route.is_bound());

            let seen: Rc<RefCell<Vec<Url>>> = Rc::new(RefCell::new(Vec::new()));
            let sink_seen = Rc::clone(&seen);
            let event = Event::new();
            let _sub = event.subscribe(move |url: &Url| sink_seen.borrow_mut().push(url.clone()));
            route.bind(event);
            openapp_signals::SignalRuntime::flush();

            assert_eq!(
                seen.borrow().iter().map(|u| u.as_str()).collect::<Vec<_>>(),
                vec!["myapp://a/1", "myapp://b/2", "myapp://c/3"],
                "the queue drains oldest-first, one per call (a coalescing drain FAILS)"
            );
            assert_eq!(route.queued(), 0);
            assert!(route.is_bound());
        });
    }

    #[test]
    fn push_after_register_goes_straight_to_the_sink() {
        openapp_test_worker::on_main(|| {
            let mut route: LaunchRoute<Vec<PathBuf>> = LaunchRoute::default();
            let seen: Rc<RefCell<Vec<Vec<PathBuf>>>> = Rc::new(RefCell::new(Vec::new()));
            let sink_seen = Rc::clone(&seen);
            let event = Event::new();
            let _sub = event
                .subscribe(move |docs: &Vec<PathBuf>| sink_seen.borrow_mut().push(docs.clone()));
            route.bind(event);
            route.push(vec![PathBuf::from("/live/1.cow")]);
            route.push(vec![
                PathBuf::from("/live/2.cow"),
                PathBuf::from("/live/3.cow"),
            ]);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![
                    vec![PathBuf::from("/live/1.cow")],
                    vec![PathBuf::from("/live/2.cow"), PathBuf::from("/live/3.cow")],
                ],
                "each event stays ONE delivery — never flattened, never split"
            );
            assert_eq!(route.queued(), 0);
        });
    }

    #[test]
    fn second_sink_replaces_the_first() {
        openapp_test_worker::on_main(|| {
            let mut route: LaunchRoute<Url> = LaunchRoute::default();
            let first: Rc<RefCell<Vec<Url>>> = Rc::new(RefCell::new(Vec::new()));
            let f = Rc::clone(&first);
            let event = Event::new();
            let _first = event.subscribe(move |u: &Url| f.borrow_mut().push(u.clone()));
            route.bind(event);
            let second: Rc<RefCell<Vec<Url>>> = Rc::new(RefCell::new(Vec::new()));
            let s = Rc::clone(&second);
            let event = Event::new();
            let _second = event.subscribe(move |u: &Url| s.borrow_mut().push(u.clone()));
            route.bind(event);
            route.push(Url::parse("myapp://x/9").unwrap());
            openapp_signals::SignalRuntime::flush();
            assert!(first.borrow().is_empty(), "the replaced sink must not fire");
            assert_eq!(second.borrow().len(), 1);
        });
    }

    #[test]
    fn process_routes_are_per_thread_and_resettable() {
        reset_for_test_support();
        push_deep_link(Url::parse("myapp://cold/1").unwrap());
        push_open_documents(vec![PathBuf::from("/cold/a.cow")]);
        assert_eq!(queued_for_test_support(), (1, 1));
        // Another thread sees its own empty slots, never this thread's queue.
        let other = std::thread::spawn(queued_for_test_support).join().unwrap();
        assert_eq!(other, (0, 0));
        reset_for_test_support();
        assert_eq!(queued_for_test_support(), (0, 0));
    }
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_platform::launch_routes::routes",
        Affinity::OwnerThread,
        &[
            "openapp_platform::launch_routes::DEEP_LINK",
            "openapp_platform::launch_routes::OPEN_DOCUMENTS",
        ],
        reset_for_test_support,
    ))?;
    Ok(())
}

#[cfg(test)]
#[test]
fn w606_registered_launch_slots_restore_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        DEEP_LINK.with(|c| {
            c.borrow_mut()
                .push(Url::parse("fixture://deep-link").unwrap())
        });
        OPEN_DOCUMENTS.with(|c| {
            c.borrow_mut()
                .push(vec![std::path::PathBuf::from("fixture.txt")])
        });
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_platform::launch_routes::routes"])
            .unwrap();
        assert_eq!(queued_for_test_support(), (0, 0));
        assert!(!DEEP_LINK.with(|c| c.borrow().is_bound()));
        assert!(!OPEN_DOCUMENTS.with(|c| c.borrow().is_bound()));
    });
}
