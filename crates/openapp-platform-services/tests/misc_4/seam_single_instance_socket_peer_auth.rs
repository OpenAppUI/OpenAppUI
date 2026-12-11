//! The Unix single-instance transport authenticates its peer (SECURITY §8.1 /
//! §8.3): on macOS and Linux a second launch hands its argv to the primary over
//! a Unix domain socket whose listener admits a connection only when the peer's
//! effective uid is the primary's own, and reads exactly one bounded frame
//! through the shared codec.
//!
//! - [`a_same_user_forward_reaches_secondary_launches_once`] — the same-uid round
//!   trip through the real service: a second service loses the lock and
//!   forwards, the listener's worker thread serves it, and the primary's
//!   `secondary_launches()` fires once with the exact argv.
//! - [`the_peer_check_admits_only_this_users_uid`] — the listener's connection
//!   handler, fed a foreign uid and an unidentifiable peer, refuses both before
//!   reading a byte of the frame; fed this process's uid, it delivers the frame.
//! - [`over_bound_and_malformed_frames_are_rejected_whole`] — the codec's
//!   bounds through a real socket: an at-bound frame is delivered, every
//!   over-bound or malformed one is rejected with nothing delivered.
//! - [`the_macos_transport_names_no_distributed_notification_center`] and
//!   [`both_unix_hosts_share_one_socket_transport`] — source presence: the
//!   unauthenticated distributed-notification observer is gone, and the two Unix
//!   hosts use one transport module.
//! - [`both_socket_ends_feed_the_kernel_peer_uid_to_the_peer_rule`] — source
//!   presence: the listener hands the handler the kernel's uid for the accepted
//!   peer, and the client checks the primary's kernel uid. No test process can
//!   connect as another user, so a live run cannot tell a real peer uid from a
//!   constant one; the source is the only place the substitution shows.
//!
//! - [`macos_already_running_forwards_over_the_same_socket`] — the macOS
//!   `already_running` carrier names this primary and forwards over the socket.
//!
//! The round trips run in a child process with `HOME` pointed at a temporary
//! directory, so the macOS lock directory (`$HOME/Library/Application Support/
//! <app_id>`) never touches the real home.

use std::cell::RefCell;
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_platform_services::single_instance_codec::{
    encode, LaunchFrame, MAX_ARGC, MAX_TOTAL_BYTES,
};
use openapp_platform_services::{
    pump_secondary_launches, serve_single_instance_connection_for_test,
    PlatformSingleInstanceService, SingleInstanceService,
};
use openapp_signals::{SignalRuntime, SignalScope};

const ROUND_TRIP_CHILD: &str = "OPENAPP_SI_SOCKET_ROUND_TRIP_CHILD";

/// This process's effective uid, read from a file it creates (the owner of a
/// new file is the creating process's effective uid).
fn own_uid() -> u32 {
    let file = tempfile::NamedTempFile::new().expect("temporary file");
    file.as_file().metadata().expect("metadata").uid()
}

/// The wire bytes of a frame: the u32 length header, then the payload.
fn framed(payload: &[u8]) -> Vec<u8> {
    let mut bytes = (payload.len() as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(payload);
    bytes
}

/// A payload in the codec's layout built by hand, so a test can write one the
/// codec's own encoder refuses (over-argc).
fn raw_payload(argv: &[&str]) -> Vec<u8> {
    let mut payload = (argv.len() as u32).to_le_bytes().to_vec();
    for arg in argv.iter().chain(std::iter::once(&"")) {
        payload.extend_from_slice(&(arg.len() as u32).to_le_bytes());
        payload.extend_from_slice(arg.as_bytes());
    }
    payload
}

/// Write `bytes` from the client end of a fresh socket pair (kept open, like a
/// secondary waiting for its verdict) and serve the server end with
/// `peer_uid`. Returns the handler's verdict and the bytes the handler left
/// unread on the server end.
fn serve(bytes: &[u8], peer_uid: Option<u32>) -> (Result<Vec<String>, String>, Vec<u8>) {
    let (mut client, mut server) = UnixStream::pair().expect("socket pair");
    let writer = {
        let bytes = bytes.to_vec();
        // A frame larger than the socket buffer would block a same-thread write.
        std::thread::spawn(move || {
            let _ = client.write_all(&bytes);
            client
        })
    };
    let verdict = serve_single_instance_connection_for_test(&mut server, peer_uid);
    let client = writer.join().expect("writer thread");
    // Close the client: whatever the handler left unread then ends at EOF.
    drop(client);
    server.set_nonblocking(false).expect("blocking read");
    let mut unread = Vec::new();
    let _ = server.read_to_end(&mut unread);
    (verdict, unread)
}

/// Run `scenario` in a child process of this test binary (the test `name`)
/// with `HOME` pointed at a fresh temporary directory; in that child, run it.
fn in_child_with_temporary_home(name: &str, scenario: fn()) {
    // The parent marks its child with the value "1"; nothing else selects the child body.
    if std::env::var(ROUND_TRIP_CHILD).as_deref() == Ok("1") {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        SignalScope::new().run(scenario);
        return;
    }
    let home = tempfile::tempdir().expect("temporary HOME");
    let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "--exact",
            &format!("seam_single_instance_socket_peer_auth::{name}"),
            "--nocapture",
        ])
        .env(ROUND_TRIP_CHILD, "1")
        .env("HOME", home.path())
        .output()
        .expect("spawn the child");
    assert!(
        output.status.success(),
        "{name} failed in the child:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Pump the launch queue until `done` (or five seconds pass), then five more
/// times so a second, unexpected delivery would show.
fn pump_until(done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() && Instant::now() < deadline {
        openapp_async::drain_main_thread_queue();
        pump_secondary_launches();
        SignalRuntime::flush();
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..5 {
        openapp_async::drain_main_thread_queue();
        pump_secondary_launches();
        SignalRuntime::flush();
    }
}

/// The same-uid round trip. A second service takes the lock path, loses it,
/// and forwards over the socket (served by the listener's worker thread); the
/// primary's `secondary_launches()` fires exactly once with the exact argv.
#[test]
fn a_same_user_forward_reaches_secondary_launches_once() {
    in_child_with_temporary_home(
        "a_same_user_forward_reaches_secondary_launches_once",
        || {
            let app_id = format!("com.openapp.tests.si-{}", std::process::id());
            // Off the main thread (a test body): the transport is a socket, not an
            // AppKit-main-thread observer, so the service constructs anywhere.
            let primary = PlatformSingleInstanceService::new();
            let lock = primary
                .try_acquire(&app_id)
                .expect("the first launch takes the lock and binds the listener");
            let seen: Rc<RefCell<Vec<Vec<String>>>> = Rc::default();
            let _subscription = {
                let seen = seen.clone();
                primary
                    .secondary_launches()
                    .subscribe(move |args| seen.borrow_mut().push(args.clone()))
            };
            SignalRuntime::flush();

            let argv: Vec<String> = ["app", "--flag", "two words", "ünïcode", "myapp://x/1"]
                .map(String::from)
                .to_vec();
            // A second service of this process loses the lock and forwards. The
            // reactive runtime is thread-affine, so it lives on this thread; the
            // primary's listener serves it from its own worker thread.
            let secondary = PlatformSingleInstanceService::new();
            assert!(
                secondary.try_acquire(&app_id).is_none(),
                "a second launch must not take the lock"
            );
            let forwarded = secondary
                .forward_args_to_primary(&argv)
                .map_err(|e| e.to_string());
            assert_eq!(
                forwarded,
                Ok(()),
                "the same-uid secondary's forward must be accepted"
            );

            pump_until(|| !seen.borrow().is_empty());
            assert_eq!(
                seen.borrow().as_slice(),
                std::slice::from_ref(&argv),
                "secondary_launches() must fire once with the forwarded argv"
            );
            drop(lock);
        },
    );
}

/// macOS `already_running`: the lockfile names this primary's pid, and its
/// `forward` closure reaches the primary over the same socket.
#[cfg(target_os = "macos")]
#[test]
fn macos_already_running_forwards_over_the_same_socket() {
    in_child_with_temporary_home(
        "macos_already_running_forwards_over_the_same_socket",
        || {
            use openapp_platform_services::macos::single_instance::MacosSingleInstanceService;
            let app_id = format!("com.openapp.tests.si-running-{}", std::process::id());
            let primary = MacosSingleInstanceService::new();
            let lock = primary
                .try_acquire(&app_id)
                .expect("the primary takes the lock");
            let running = primary
                .already_running(&app_id)
                .expect("the lockfile names a primary");
            assert_eq!(running.pid, std::process::id());
            let seen: Rc<RefCell<Vec<Vec<String>>>> = Rc::default();
            let _subscription = {
                let seen = seen.clone();
                primary
                    .secondary_launches()
                    .subscribe(move |args| seen.borrow_mut().push(args.clone()))
            };
            SignalRuntime::flush();
            let argv = vec!["app".to_owned(), "--second".to_owned()];
            // The listener's worker thread answers; this thread need not pump to get
            // the verdict.
            assert_eq!((running.forward)(&argv).map_err(|e| e.to_string()), Ok(()));
            pump_until(|| !seen.borrow().is_empty());
            assert_eq!(seen.borrow().as_slice(), std::slice::from_ref(&argv));
            drop(lock);
        },
    );
}

/// The listener's connection handler admits only this user's uid, and refuses
/// a foreign or unidentifiable peer before reading one byte of its frame.
#[test]
fn the_peer_check_admits_only_this_users_uid() {
    let own = own_uid();
    let argv = vec!["app".to_owned(), "document.txt".to_owned()];
    let bytes = framed(
        &encode(&LaunchFrame {
            argv: argv.clone(),
            activation_token: None,
        })
        .expect("encodes"),
    );

    let (verdict, unread) = serve(&bytes, Some(own));
    assert_eq!(
        verdict,
        Ok(argv),
        "a peer with this process's uid must be served"
    );
    assert!(unread.is_empty(), "an admitted frame is read whole");

    let foreign = own.wrapping_add(1);
    let (verdict, unread) = serve(&bytes, Some(foreign));
    let refusal = verdict.expect_err("a peer with a foreign uid must be refused");
    assert!(
        refusal.contains(&foreign.to_string()),
        "the refusal must name the foreign uid {foreign}: {refusal:?}"
    );
    assert_eq!(
        unread, bytes,
        "a foreign peer is refused before a byte of its frame is read"
    );

    let (verdict, unread) = serve(&bytes, None);
    assert!(
        verdict.is_err(),
        "a peer whose uid cannot be read must be refused"
    );
    assert_eq!(
        unread, bytes,
        "an unidentified peer is refused before a byte is read"
    );
}

/// The codec's bounds through a real socket: at-bound frames are delivered,
/// over-bound and malformed frames are rejected whole.
#[test]
fn over_bound_and_malformed_frames_are_rejected_whole() {
    let own = own_uid();

    // At the bounds: MAX_ARGC arguments, and a payload of exactly MAX_TOTAL_BYTES.
    let at_argc: Vec<String> = vec![String::from("a"); MAX_ARGC];
    let payload = encode(&LaunchFrame {
        argv: at_argc.clone(),
        activation_token: None,
    })
    .unwrap();
    assert_eq!(serve(&framed(&payload), Some(own)).0, Ok(at_argc));
    let filler = "y".repeat(MAX_TOTAL_BYTES - 12);
    let payload = encode(&LaunchFrame {
        argv: vec![filler.clone()],
        activation_token: None,
    })
    .unwrap();
    assert_eq!(payload.len(), MAX_TOTAL_BYTES);
    assert_eq!(serve(&framed(&payload), Some(own)).0, Ok(vec![filler]));

    // Over the bounds and malformed: every one rejected, nothing delivered.
    let over_argc: Vec<&str> = vec!["a"; MAX_ARGC + 1];
    let valid = encode(&LaunchFrame {
        argv: vec!["app".into()],
        activation_token: None,
    })
    .unwrap();
    let mut trailing = valid.clone();
    trailing.push(0);
    let mut bad_utf8 = raw_payload(&["app"]);
    bad_utf8[8] = 0xFF;
    let mut truncated = framed(&valid);
    truncated.pop();
    let over_header = ((MAX_TOTAL_BYTES + 1) as u32).to_le_bytes().to_vec();
    for (case, bytes) in [
        ("MAX_ARGC + 1 arguments", framed(&raw_payload(&over_argc))),
        ("a length header over MAX_TOTAL_BYTES", over_header),
        ("a payload with trailing bytes", framed(&trailing)),
        ("a payload that is not UTF-8", framed(&bad_utf8)),
        ("a payload shorter than its header", truncated),
        ("a connection closed before a header", Vec::new()),
    ] {
        let (verdict, _) = serve(&bytes, Some(own));
        assert!(
            verdict.is_err(),
            "{case} must be rejected whole, got {verdict:?}"
        );
    }
}

/// The macOS transport no longer rides the distributed notification center,
/// whose sender identity is self-declared.
#[test]
fn the_macos_transport_names_no_distributed_notification_center() {
    let source = include_str!("../../src/macos/single_instance.rs");
    assert!(
        !source.contains("NSDistributedNotificationCenter"),
        "src/macos/single_instance.rs still names NSDistributedNotificationCenter: any \
         process in the user session can post a matching notification"
    );
    let manifest = include_str!("../../Cargo.toml");
    assert!(
        !manifest.contains("\"NSDistributedNotificationCenter\""),
        "Cargo.toml still enables the objc2-foundation NSDistributedNotificationCenter feature"
    );
}

/// macOS and Linux share one socket transport (listener, peer check, client).
#[test]
fn both_unix_hosts_share_one_socket_transport() {
    for (host, source) in [
        ("macOS", include_str!("../../src/macos/single_instance.rs")),
        ("Linux", include_str!("../../src/linux/single_instance.rs")),
    ] {
        assert!(
            source.contains("unix_socket::listen") && source.contains("unix_socket::forward"),
            "the {host} single-instance service must listen and forward through the shared \
             `unix_socket` transport"
        );
    }
}

/// The uid each socket end checks is the kernel's uid for the other end: the
/// listener reads the accepted peer's uid and hands that value to the
/// connection handler, which is the only path to a frame; the client checks
/// the primary's uid before it writes. A handler fed a constant (`Some(own)`)
/// would admit every user, and no same-user round trip could notice.
#[test]
fn both_socket_ends_feed_the_kernel_peer_uid_to_the_peer_rule() {
    let source = include_str!("../../src/unix_socket.rs");
    // The production part ends where the test-support door begins.
    let production = source
        .split("/// **Test support**")
        .next()
        .expect("split yields one part");
    let flat: String = production.split_whitespace().collect::<Vec<_>>().join(" ");

    assert!(
        flat.contains("let own = own_euid();"),
        "the listener must compare against this process's effective uid (`let own = own_euid();`)"
    );
    assert_eq!(
        flat.matches("let peer = ").count(),
        1,
        "the listener binds the peer uid once"
    );
    assert!(
        flat.contains("let peer = peer_euid(&stream); match serve(&mut stream, peer, own)"),
        "the listener must read the accepted stream's kernel uid (`peer_euid(&stream)`) and hand \
         exactly that value to `serve`"
    );
    // `serve` is the only door to a frame, and the accept arm its only caller.
    let serve_calls = flat.matches("serve(").count() - flat.matches("fn serve(").count();
    assert_eq!(
        serve_calls, 1,
        "`serve` must have exactly one production caller, the accept arm"
    );
    // Every peer check either sits inside `serve` (its parameters) or reads the
    // kernel uid in place.
    let admit_calls = flat.matches("admit_peer(").count() - flat.matches("fn admit_peer(").count();
    assert_eq!(
        admit_calls, 2,
        "`admit_peer` is called by `serve` and by `forward`, nowhere else"
    );
    assert!(
        flat.contains("admit_peer(peer, own).map_err(Refusal::Peer)?;"),
        "`serve` must refuse through the peer rule before it reads"
    );
    assert!(
        flat.contains("admit_peer(peer_euid(&stream), own_euid())"),
        "`forward` must check the primary's kernel uid against this process's own"
    );
}
