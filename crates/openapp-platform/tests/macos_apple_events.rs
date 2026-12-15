//! Unsafe tests T3 — the inbound Apple-event doors, dispatched for real.
//!
//! `install_url_apple_event_handler` and `install_open_documents_apple_event_handler`
//! register OpenApp's handlers on the shared `NSAppleEventManager`; the OS then
//! calls them when a `kAEGetURL` (deep link) or `kAEOpenDocuments` (Finder
//! open) event arrives. This binary builds those events itself and hands them
//! to the SAME manager through `dispatchRawAppleEvent:withRawReply:handlerRefCon:`
//! — the manager looks up the registered handler and calls it, exactly as for
//! an event from the OS — and asserts what the handler did:
//!
//! - a GURL event with a URL string lands ONE deep link in the launch route; a
//!   string that is not a URL and an event with no direct object are answered
//!   (the manager reports `noErr`: our handler ran) and route nothing;
//! - an odoc event with a two-file list lands ONE open-documents delivery;
//! - with OpenApp's odoc handler removed the manager reports
//!   `errAEEventNotHandled`; posting `NSApplicationWillFinishLaunchingNotification`
//!   makes the handler's observer re-register it, and the next odoc is handled.
//!
//! # Why `harness = false`
//!
//! Both installs (and the `MainThreadOnly` handler classes) need a
//! `MainThreadMarker` — the REAL process main thread; libtest runs `#[test]`
//! fns on worker threads. With `harness = false` this `main()` IS the main
//! thread. The `[[test]] name = "macos_apple_events", harness = false,
//! required-features = ["__test-support"]` stanza lives in this crate's
//! `Cargo.toml` (`__test-support` for `launch_routes::queued_for_test_support`).
//!
//! # DO NOT delete / weaken.

// The whole live binary is macOS-only, but a `harness = false` test target
// still needs a `main` on every OS; the body lives in a cfg-gated module.
#[cfg(target_os = "macos")]
mod macos_only {
    use std::ffi::c_void;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Sel};
    use objc2::{msg_send, msg_send_id, sel, ClassType};
    use objc2_app_kit::NSApplicationWillFinishLaunchingNotification;
    use objc2_foundation::{
        MainThreadMarker, NSAppleEventDescriptor, NSAppleEventManager, NSNotificationCenter,
        NSString, NSURL,
    };
    use openapp_platform::launch_routes::queued_for_test_support;
    use openapp_platform::macos::open_documents_apple_event::install_open_documents_apple_event_handler;
    use openapp_platform::macos::url_apple_event::install_url_apple_event_handler;

    /// `'GURL'` — `kInternetEventClass` and `kAEGetURL`.
    const GURL: u32 = 0x4755_524C;
    /// `'aevt'` — `kCoreEventClass`.
    const AEVT: u32 = 0x6165_7674;
    /// `'odoc'` — `kAEOpenDocuments`.
    const ODOC: u32 = 0x6F64_6F63;
    /// `'ansr'` — `kAEAnswer`, the reply event's id.
    const ANSR: u32 = 0x616E_7372;
    /// `'----'` — `keyDirectObject`.
    const DIRECT_OBJECT: u32 = 0x2D2D_2D2D;

    fn check(name: &str, cond: bool) {
        if cond {
            println!("PASS: {name}");
        } else {
            println!("FAIL: {name}");
            std::process::exit(1);
        }
    }

    /// An Apple event of `class` / `id` addressed to no one (the manager
    /// dispatches it locally), with `direct` as its direct object if given.
    fn apple_event(
        class: u32,
        id: u32,
        direct: Option<&NSAppleEventDescriptor>,
    ) -> Retained<NSAppleEventDescriptor> {
        // SAFETY: `+appleEventWithEventClass:eventID:targetDescriptor:returnID:
        // transactionID:` is the documented constructor; its arguments are an
        // OSType, an OSType, a nullable descriptor, an `AEReturnID` (i16;
        // -1 = kAutoGenerateReturnID) and an `AETransactionID` (i32; 0 =
        // kAnyTransactionID) — the Rust types below encode exactly those.
        let event: Retained<NSAppleEventDescriptor> = unsafe {
            msg_send_id![
                NSAppleEventDescriptor::class(),
                appleEventWithEventClass: class,
                eventID: id,
                targetDescriptor: None::<&NSAppleEventDescriptor>,
                returnID: -1i16,
                transactionID: 0i32,
            ]
        };
        if let Some(direct) = direct {
            // SAFETY: `-setParamDescriptor:forKeyword:` takes a live descriptor
            // and an OSType keyword; the event copies the parameter in.
            let _: () = unsafe {
                msg_send![&*event, setParamDescriptor: direct, forKeyword: DIRECT_OBJECT]
            };
        }
        event
    }

    /// `-[NSAppleEventDescriptor aeDesc]`: the `const AEDesc *` the descriptor
    /// wraps (valid while the descriptor lives).
    fn ae_desc(descriptor: &NSAppleEventDescriptor) -> *const c_void {
        type AeDesc = unsafe extern "C" fn(*const AnyObject, Sel) -> *const c_void;
        // SAFETY: `objc_msgSend` called through the method's exact C signature
        // (`- (const AEDesc *)aeDesc`); the receiver is a live descriptor. The
        // typed cast stands in for `msg_send!`, whose encoding check cannot
        // spell the opaque `AEDesc` struct.
        unsafe {
            let send: AeDesc =
                std::mem::transmute(objc2::ffi::objc_msgSend as unsafe extern "C" fn());
            send(
                descriptor as *const NSAppleEventDescriptor as *const AnyObject,
                sel!(aeDesc),
            )
        }
    }

    /// Hand `event` to the shared manager as the OS would; the `OSErr` it
    /// returns (`0` = a registered handler took it).
    fn dispatch(event: &NSAppleEventDescriptor) -> i16 {
        let reply = apple_event(AEVT, ANSR, None);
        type Dispatch = unsafe extern "C" fn(
            *const AnyObject,
            Sel,
            *const c_void,
            *const c_void,
            *mut c_void,
        ) -> i16;
        // SAFETY: `-dispatchRawAppleEvent:withRawReply:handlerRefCon:` through
        // its exact C signature (`- (OSErr)dispatchRawAppleEvent:(const
        // AppleEvent *) withRawReply:(AppleEvent *) handlerRefCon:(SRefCon)`).
        // Both AEDesc pointers belong to descriptors alive across the call;
        // the manager calls the handler synchronously and returns.
        unsafe {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            let send: Dispatch =
                std::mem::transmute(objc2::ffi::objc_msgSend as unsafe extern "C" fn());
            send(
                &*manager as *const NSAppleEventManager as *const AnyObject,
                sel!(dispatchRawAppleEvent:withRawReply:handlerRefCon:),
                ae_desc(event),
                ae_desc(&reply),
                std::ptr::null_mut(),
            )
        }
    }

    fn string_descriptor(s: &str) -> Retained<NSAppleEventDescriptor> {
        // SAFETY: `+descriptorWithString:` is the bound constructor; `s` is live.
        unsafe { NSAppleEventDescriptor::descriptorWithString(&NSString::from_str(s)) }
    }

    fn file_list(paths: &[&str]) -> Retained<NSAppleEventDescriptor> {
        // SAFETY: `+fileURLWithPath:`, `+descriptorWithFileURL:`,
        // `+listDescriptor` and `-insertDescriptor:atIndex:` (1-based) are the
        // bound value constructors; each argument is live for its call.
        unsafe {
            let list = NSAppleEventDescriptor::listDescriptor();
            for (i, path) in paths.iter().enumerate() {
                let url = NSURL::fileURLWithPath(&NSString::from_str(path));
                list.insertDescriptor_atIndex(
                    &NSAppleEventDescriptor::descriptorWithFileURL(&url),
                    i as isize + 1,
                );
            }
            list
        }
    }

    /// TESTED-BY target for `url_apple_event.rs`: the GURL handler is created,
    /// registered, and — dispatched to — parses the direct object into one deep
    /// link; a non-URL string and a missing direct object are taken and dropped.
    fn gurl_event_dispatches_through_the_installed_handler() {
        install_url_apple_event_handler();
        let (links, _) = queued_for_test_support();
        let ok = dispatch(&apple_event(
            GURL,
            GURL,
            Some(&string_descriptor("openapp-t3://deep/link?x=1")),
        ));
        check("gurl: a URL event is handled (noErr)", ok == 0);
        check(
            "gurl: the URL lands ONE deep link in the launch route",
            queued_for_test_support().0 == links + 1,
        );
        let not_url = dispatch(&apple_event(
            GURL,
            GURL,
            Some(&string_descriptor("not a url")),
        ));
        check(
            "gurl: a non-URL string is still handled by OUR handler (noErr)",
            not_url == 0,
        );
        let bare = dispatch(&apple_event(GURL, GURL, None));
        check(
            "gurl: an event with no direct object is handled by OUR handler (noErr)",
            bare == 0,
        );
        check(
            "gurl: neither routes a deep link",
            queued_for_test_support().0 == links + 1,
        );
    }

    /// TESTED-BY target for `open_documents_apple_event.rs`: the odoc handler
    /// is created (with its WillFinishLaunching observer), registered, and —
    /// dispatched to — delivers the file list as ONE open-documents event.
    fn odoc_event_dispatches_through_the_installed_handler() {
        install_open_documents_apple_event_handler();
        let (_, docs) = queued_for_test_support();
        let list = file_list(&["/tmp/openapp-t3-a.txt", "/tmp/openapp-t3-b.txt"]);
        let ok = dispatch(&apple_event(AEVT, ODOC, Some(&list)));
        check("odoc: a two-file event is handled (noErr)", ok == 0);
        check(
            "odoc: the list lands ONE open-documents delivery",
            queued_for_test_support().1 == docs + 1,
        );
    }

    /// TESTED-BY target for the odoc handler's WillFinishLaunching observer:
    /// with the handler removed the manager answers errAEEventNotHandled;
    /// AppKit's WillFinishLaunching notification makes the observer
    /// re-register it, and the next odoc is handled and delivered.
    fn will_finish_launching_reregisters_the_odoc_handler() {
        install_open_documents_apple_event_handler();
        // SAFETY: `-removeEventHandlerForEventClass:andEventID:` takes two
        // OSTypes; the manager is the live shared singleton.
        unsafe {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            let _: () =
                msg_send![&*manager, removeEventHandlerForEventClass: AEVT, andEventID: ODOC];
        }
        let list = file_list(&["/tmp/openapp-t3-c.txt"]);
        let unhandled = dispatch(&apple_event(AEVT, ODOC, Some(&list)));
        println!("INFO: odoc with the handler removed answered OSErr {unhandled}");
        check(
            "will-finish: with the handler removed the odoc goes unhandled (an OSErr)",
            unhandled != 0,
        );
        let (_, docs) = queued_for_test_support();
        // SAFETY: `+defaultCenter` is the process singleton; the notification
        // name is AppKit's exported constant; `postNotificationName:object:`
        // delivers synchronously to the registered observers.
        unsafe {
            NSNotificationCenter::defaultCenter()
                .postNotificationName_object(NSApplicationWillFinishLaunchingNotification, None);
        }
        check(
            "will-finish: after the notification OUR handler takes the odoc again",
            dispatch(&apple_event(AEVT, ODOC, Some(&list))) == 0,
        );
        check(
            "will-finish: and delivers it",
            queued_for_test_support().1 == docs + 1,
        );
    }

    pub(super) fn main() {
        // nextest / libtest `--list` protocol (REQUIRED for `harness = false`).
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--list") {
            if !args.iter().any(|a| a == "--ignored") {
                println!("macos_apple_events: test");
            }
            return;
        }
        if MainThreadMarker::new().is_none() {
            println!("FAIL: macos_apple_events main() is not on the process main thread");
            std::process::exit(1);
        }
        gurl_event_dispatches_through_the_installed_handler();
        odoc_event_dispatches_through_the_installed_handler();
        will_finish_launching_reregisters_the_odoc_handler();
        println!("macos_apple_events: all scenarios passed");
    }
}

#[cfg(target_os = "macos")]
fn main() {
    macos_only::main()
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("SKIP: macos_apple_events is a macOS-only live binary (AppKit main thread); nothing to run here");
}
