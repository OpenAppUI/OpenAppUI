//! w5-209: file scopes retire out of order without displacing the current sink.
use openapp_devtools::install_chrome_json_file;
use openapp_trace::{Subscriber, Trace};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc, Arc,
};
use std::time::Duration;

struct Count(Arc<AtomicUsize>);
impl Subscriber for Count {
    fn on_trace(&mut self, _: Trace<'_>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
fn event(name: &'static str) {
    openapp_trace::__dispatch(Trace::Event {
        name,
        parent: None,
        fields: &[],
        wall_time_ns: 0,
    });
}

// SEAM-TEST-TAXONOMY: cell=TRACE×SubscriberScope; kind=ship-gate; mechanism=A/B/drop-A keeps B alive, immediately flushes A, and B drop restores the original sink while both writer joins finish
#[test]
fn older_file_handle_drop_preserves_newer_sink_and_joins_both_writers() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/style-axes-evidence/codex-batch10/w5-209")
        .join(std::process::id().to_string());
    std::fs::create_dir_all(&root).unwrap();
    let (done, rx) = mpsc::channel();
    // All trace-slot access, including both handle drops, stays on ONE owner
    // thread. The test thread only waits for completion; no handle crosses it.
    let owner = std::thread::spawn(move || {
        let result = std::panic::catch_unwind(|| {
            let count = Arc::new(AtomicUsize::new(0));
            drop(openapp_trace::set_subscriber(Box::new(Count(
                count.clone(),
            ))));
            let a_path = root.join("a.jsonl");
            let b_path = root.join("b.jsonl");
            let joins = openapp_devtools::ChromeJsonFileHandle::joined_writer_count_for_test();
            let a = install_chrome_json_file(&a_path);
            event("a-only");
            let b = install_chrome_json_file(&b_path);
            event("a-and-b");
            eprintln!("w5-209: dropping older A while B occupies the subscriber slot");
            drop(a);
            assert_eq!(
                openapp_devtools::ChromeJsonFileHandle::joined_writer_count_for_test(),
                joins + 1,
                "non-current drop joins A"
            );
            let a_bytes = std::fs::read_to_string(&a_path).unwrap();
            assert_eq!(
                a_bytes.lines().count(),
                2,
                "A writer is joined and flushed at A's drop"
            );
            event("b-after-a-drop");
            drop(b);
            assert_eq!(
                openapp_devtools::ChromeJsonFileHandle::joined_writer_count_for_test(),
                joins + 2,
                "current drop joins B"
            );
            let b_bytes = std::fs::read_to_string(&b_path).unwrap();
            assert_eq!(
                b_bytes.lines().count(),
                2,
                "B survives A's drop, then joins and flushes its own writer"
            );
            assert!(
                b_bytes.contains("b-after-a-drop"),
                "the current B sink must survive"
            );
            event("original-after-b-drop");
            assert_eq!(
                count.load(Ordering::SeqCst),
                4,
                "the original sink receives each event once and is restored"
            );
            drop(openapp_trace::clear_subscriber());
        });
        let _ = done.send(result.is_ok());
    });
    let finished = rx.recv_timeout(Duration::from_secs(5));
    assert!(matches!(finished,Ok(true)),"w5-209: older A's drop must leave B installed and join A's writer; owner completion={finished:?} (a blocked join is the stale-subscriber restore defect)");
    owner.join().unwrap();
}

fn non_send_owner(source: &str) -> bool {
    let ast = syn::parse_file(source).unwrap();
    let mut marker = false;
    let mut override_send = false;
    for item in ast.items {
        match item {
            syn::Item::Struct(s) if s.ident == "ChromeJsonFileHandle" => {
                marker=s.fields.iter().any(|field| {
                    let syn::Type::Path(p)=&field.ty else{return false};
                    let Some(last)=p.path.segments.last() else{return false};
                    if last.ident!="PhantomData" {return false}
                    let syn::PathArguments::AngleBracketed(args)=&last.arguments else{return false};
                    args.args.iter().any(|a| matches!(a,syn::GenericArgument::Type(syn::Type::Ptr(p)) if p.mutability.is_none()))
                });
            }
            syn::Item::Impl(i) => {
                if let (Some((_, trait_path, _)), syn::Type::Path(p)) = (&i.trait_, &*i.self_ty) {
                    override_send |= p
                        .path
                        .segments
                        .last()
                        .is_some_and(|p| p.ident == "ChromeJsonFileHandle")
                        && trait_path
                            .segments
                            .last()
                            .is_some_and(|p| p.ident == "Send" || p.ident == "Sync");
                }
            }
            _ => {}
        }
    }
    marker && !override_send
}
// SEAM-TEST-TAXONOMY: cell=TRACE×OwnerAffinity; kind=guard; mechanism=AP15 actual PhantomData raw-pointer marker rejects auto-Send ownership and explicit Send/Sync overrides, with comment decoy controls
#[test]
fn chrome_file_owner_is_non_send_by_type() {
    assert!(non_send_owner(
        "struct ChromeJsonFileHandle { owner: std::marker::PhantomData<*const ()> }"
    ));
    assert!(!non_send_owner(
        "// PhantomData<*const ()>\nstruct ChromeJsonFileHandle { writer: usize }"
    ));
    assert!(!non_send_owner("struct ChromeJsonFileHandle { owner: std::marker::PhantomData<*const ()> } unsafe impl Send for ChromeJsonFileHandle {}"));
    assert!(
        non_send_owner(include_str!("../../src/inner/chrome_json.rs")),
        "w5-209: ChromeJsonFileHandle must be !Send/!Sync by a real ownership marker"
    );
}
