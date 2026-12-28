//! REACH witness for the memo-equality tier (adversarial findings **N2** + **P1**).
//!
//! # What this pins, and why it exists
//!
//! `derived`'s bound moved from `T: PartialEq` to `T: MemoEq` — a **total**
//! equality — because `NaN != NaN` permanently defeated the memo (P1). That is
//! a bound *tightening*, and a bound tightening has a failure mode the P1
//! witness cannot see: the framework's own public value types silently fall
//! **outside** `derived`, and an application cannot repair them (the orphan
//! rule forbids an app from implementing a framework trait for a framework
//! type). The first shipped attempt did exactly that — `derived(|| locale)`,
//! `derived(|| color)`, `derived(|| theme)` all stopped compiling, and two of
//! the owning crates could not even declare the marker because they had no edge
//! to the crate the trait lived in.
//!
//! This file is the standing gate on that. It is an **umbrella** test on
//! purpose: an umbrella-only app (the P0.13 discipline) is exactly the consumer
//! that cannot patch a gap, so reach is pinned from where it is smallest.
//!
//! # Why it is band-aid-immune
//!
//! Every arm calls **plain `derived`** on a **real framework type** and then
//! *observes the memo*: it drives the source through a value sequence and
//! compares the downstream observation log against an independently computed
//! pure reference. A fix that restored compilation while breaking the memo
//! (e.g. by making every compare return `false`) fails the log comparison; a
//! fix that restored the memo by re-widening the bound back to `PartialEq`
//! fails the `NaN` arms. Nothing here can be greened by touching a test
//! fixture: the types are the framework's own, named through the umbrella.

use openapp::prelude::*;
use openapp::{Color, LayoutDirection, Locale, Point, Rect, SignalId, Size, Theme};
use openapp_signals::SignalRuntime;

use std::cell::RefCell;
use std::rc::Rc;

/// Drive `src` through `seq`, flushing between writes, and return the values
/// the `derived` NOTIFIED downstream (one entry per effect run after the
/// initial one).
fn observed<S, T>(src: &Signal<S>, seq: &[S], d: &ReadSignal<T>) -> Vec<T>
where
    S: Clone + MemoEq + 'static,
    T: Clone + MemoEq + std::fmt::Debug + 'static,
{
    let log: Rc<RefCell<Vec<T>>> = Rc::new(RefCell::new(Vec::new()));
    let _e = {
        let log = Rc::clone(&log);
        let d = d.clone();
        guarded_root_effect(move || {
            log.borrow_mut().push(d.get());
        })
    };
    SignalRuntime::flush();
    log.borrow_mut().clear(); // drop the initial run; we want the NOTIFICATIONS
    for v in seq {
        src.set(v.clone());
        SignalRuntime::flush();
    }
    log.borrow().clone()
}

/// The reference: what a *correct* memo notifies for `seq` mapped through `f`,
/// starting from `initial` — one entry per genuine change, none for a repeat.
fn reference<S: Clone, T: Clone + MemoEq>(initial: &S, seq: &[S], f: impl Fn(&S) -> T) -> Vec<T> {
    let mut last = f(initial);
    let mut out = Vec::new();
    for v in seq {
        let next = f(v);
        if !next.memo_eq(&last) {
            out.push(next.clone());
        }
        last = next;
    }
    out
}

#[test]
fn a_locale_flows_through_plain_derived_and_memoizes() {
    let _scope = SignalScope::new();

    let en: Locale = "en-US".parse().unwrap();
    let ar: Locale = "ar-EG".parse().unwrap();
    let he: Locale = "he-IL".parse().unwrap();

    let src = Signal::new(en.clone());
    // PLAIN `derived` on a framework `Eq` value type from the bottom crate.
    let dir = derived({
        let src = src.clone();
        move || match src.get().language() {
            "ar" | "he" => LayoutDirection::Rtl,
            _ => LayoutDirection::Ltr,
        }
    });

    // A sequence with a REPEAT (ar → he, both Rtl) and a RETURN to an earlier
    // value, so a memo that is off (notifies always) and a memo that is frozen
    // (never notifies) both diverge from the reference.
    let seq = [ar.clone(), he.clone(), en.clone(), ar.clone()];
    let got = observed(&src, &seq, &dir);
    let want = reference(&en, &seq, |l| match l.language() {
        "ar" | "he" => LayoutDirection::Rtl,
        _ => LayoutDirection::Ltr,
    });
    assert_eq!(
        got, want,
        "LayoutDirection derived did not memoize as a memo"
    );
    assert_eq!(
        want.len(),
        3,
        "reference sanity: ar(flip) he(same) en(flip) ar(flip)"
    );
}

#[test]
fn a_color_and_a_theme_flow_through_plain_derived() {
    let _scope = SignalScope::new();

    let dark = Signal::new(false);

    // `openapp_paint::Color` — an `Eq` framework type with NO signals edge in
    // its owning crate. This is the type the reach regression was found on.
    let fg = derived({
        let dark = dark.clone();
        move || {
            if dark.get() {
                Color::from_rgba_u32(0xFF_FF_FF_FF)
            } else {
                Color::from_rgba_u32(0x00_00_00_FF)
            }
        }
    });

    // `openapp_style::Theme` — a FLOAT-BEARING framework type (`font_size_body:
    // f32`), so it rides the field-wise route, not the marker.
    let theme = derived({
        let dark = dark.clone();
        move || {
            if dark.get() {
                Theme::dark()
            } else {
                Theme::light()
            }
        }
    });

    SignalRuntime::flush();
    assert_eq!(fg.get(), Color::from_rgba_u32(0x00_00_00_FF));
    assert!(!theme.get().is_dark());

    dark.set(true);
    SignalRuntime::flush();
    assert_eq!(fg.get(), Color::from_rgba_u32(0xFF_FF_FF_FF));
    assert!(theme.get().is_dark());
}

#[test]
fn the_reactive_runtimes_own_value_types_flow_through_plain_derived() {
    let _scope = SignalScope::new();

    // `openapp::SignalId` — the reactive runtime's OWN public value type, and
    // a first-class umbrella export with a BINDING rationale (P3.10 /
    // Pitfall 9: hot-reload signal-scope preservation compares
    // `signal.id() == prior_id`). `openapp-signals` is the one crate whose
    // types the tier's first two passes skipped, precisely because it is the
    // crate that DEFINES `derived` — so nobody thought of it as a consumer.
    // An umbrella-only app cannot repair the gap: both the trait and the type
    // are foreign to it.
    let a = Signal::new(1_i32);
    let b = Signal::new(2_i32);
    let (id_a, id_b) = (a.id(), b.id());

    let pick_a = Signal::new(true);
    let selected: ReadSignal<SignalId> = derived({
        let pick_a = pick_a.clone();
        let (a, b) = (a.clone(), b.clone());
        move || if pick_a.get() { a.id() } else { b.id() }
    });

    // REPEAT (true → true) and a RETURN, so an always-notify memo and a frozen
    // memo both diverge from the reference.
    let seq = [true, false, false, true];
    let got = observed(&pick_a, &seq, &selected);
    let want = reference(&true, &seq, |p| if *p { id_a } else { id_b });
    assert_eq!(got, want, "SignalId derived did not memoize as a memo");
    assert_eq!(
        want.len(),
        2,
        "reference sanity: true(same) false(flip) false(same) true(flip)"
    );

    // The rest of the crate's public value-type set, pinned at COMPILE time
    // (they are identity/diagnostic values — there is no interesting memo
    // sequence to drive, but a `derived` over one must still compile).
    fn reaches_derived<T: Clone + MemoEq>() {}
    reaches_derived::<SignalId>();
    reaches_derived::<openapp_signals::ScopeId>();
    reaches_derived::<openapp_signals::FieldTag>();
    reaches_derived::<openapp_signals::leak_sentinel::MintKind>();
}

#[test]
fn geometry_flows_through_plain_derived_and_is_reflexive_on_nan() {
    let _scope = SignalScope::new();

    // The P1 shape, on the framework's own geometry types: a zero extent makes
    // the ratio NaN, and a NaN-valued derived must STILL memoize.
    let extent = Signal::new(0.0_f32);
    let ratio = derived({
        let extent = extent.clone();
        move || {
            let e = extent.get();
            // `0.0 / 0.0` is NaN — the layout-ratio-over-a-zero-extent shape.
            Size {
                width: e / e,
                height: 1.0,
            }
        }
    });

    let runs = Rc::new(RefCell::new(0_u32));
    let _e = {
        let runs = Rc::clone(&runs);
        let ratio = ratio.clone();
        guarded_root_effect(move || {
            let _ = ratio.get();
            *runs.borrow_mut() += 1;
        })
    };
    SignalRuntime::flush();
    *runs.borrow_mut() = 0;

    assert!(ratio.get().width.is_nan(), "precondition: the ratio is NaN");

    // Ten NO-OP writes to the dep. A NaN-defeated memo re-notifies on all ten
    // (the measured P1 signature); a working total equality notifies zero times.
    for _ in 0..10 {
        extent.set(0.0);
        SignalRuntime::flush();
    }
    assert_eq!(
        *runs.borrow(),
        0,
        "a NaN-valued Size derived re-notified on a no-op write — P1 is back"
    );

    // …and a REAL change is still delivered (no over-suppression).
    extent.set(4.0);
    SignalRuntime::flush();
    assert_eq!(*runs.borrow(), 1);
    assert_eq!(ratio.get().width, 1.0);
}

#[test]
fn composite_geometry_with_a_nan_field_still_reports_a_changed_sibling() {
    let _scope = SignalScope::new();

    // The OVER-SUPPRESSION guard at the framework-type level: a `Rect` whose
    // origin is NaN but whose size CHANGED must notify. The rejected
    // irreflexivity guard ("both sides self-unequal ⇒ unchanged") would
    // silently swallow this.
    let h = Signal::new(1.0_f32);
    let r = derived({
        let h = h.clone();
        move || Rect {
            origin: Point::new(f32::NAN, 0.0),
            size: Size {
                width: 10.0,
                height: h.get(),
            },
        }
    });

    let runs = Rc::new(RefCell::new(0_u32));
    let _e = {
        let runs = Rc::clone(&runs);
        let r = r.clone();
        guarded_root_effect(move || {
            let _ = r.get();
            *runs.borrow_mut() += 1;
        })
    };
    SignalRuntime::flush();
    *runs.borrow_mut() = 0;

    h.set(2.0);
    SignalRuntime::flush();
    assert_eq!(
        *runs.borrow(),
        1,
        "a changed sibling field next to a NaN was suppressed — the rejected \
         irreflexivity guard is back"
    );
    assert_eq!(r.get().size.height, 2.0);
}

/// COMPILE-REACH + memo arm for the `devtools` feature's shipping types.
///
/// `openapp::DevToolsWindowId` / `DevToolsHotkey` / `OpenError` are first-class umbrella exports (`openapp/src/lib.rs`,
/// `#[cfg(feature = "devtools")]`) — the surface `examples/counter --features
/// devtools` names. They compiled under the old `T: PartialEq` bound and
/// stopped compiling under `T: MemoEq`, and an umbrella-only app cannot repair
/// that: both trait and type are foreign to it.
///
/// `devtools` is a SHIPPING feature, not a `#[cfg(test)]` gate, so the
/// test-only-cfg exclusion class does not cover it. The bound calls below are
/// the witness: a missing declaration is a **compile error** here, which is
/// precisely the failure mode — no runtime assertion can be band-aided into
/// place to hide it.
#[cfg(feature = "devtools")]
#[test]
fn devtools_shipping_types_flow_through_plain_derived() {
    fn reaches<T: Clone + MemoEq>() {}

    // Umbrella exports.
    reaches::<openapp::DevToolsWindowId>();
    reaches::<openapp::DevToolsHotkey>();
    reaches::<openapp::OpenError>();
    // The pane-side value types, reached through the crate itself.
    reaches::<openapp_devtools::panes::SignalGraphEdge>();
    reaches::<openapp_devtools::CellKind>();
    reaches::<openapp_devtools::DirtyDiffPivot>();
    reaches::<openapp_devtools::FlameMode>();
    reaches::<openapp_devtools::ReconstructEdge>();

    // …and the memo actually memoizes on one of them, so a declaration that
    // compiled by always-reporting-changed would still fail.
    let _scope = SignalScope::new();
    let src = Signal::new(0_u8);
    let e = derived({
        let src = src.clone();
        move || {
            if src.get() % 2 == 0 {
                openapp::OpenError::UnknownHandle
            } else {
                openapp::OpenError::RuntimeUnavailable
            }
        }
    });
    let seq = [1_u8, 3, 2, 0];
    let got = observed(&src, &seq, &e);
    let want = reference(&0_u8, &seq, |n| {
        if n % 2 == 0 {
            openapp::OpenError::UnknownHandle
        } else {
            openapp::OpenError::RuntimeUnavailable
        }
    });
    assert_eq!(got, want, "OpenError derived did not memoize as a memo");
    assert_eq!(
        want.len(),
        2,
        "reference sanity: 1(flip) 3(same) 2(flip) 0(same)"
    );
}

/// SOURCE-PRESENCE arm (house AP#15 idiom): the reach property itself.
///
/// The runtime arms above prove that the *four* framework types they name
/// compile under plain `derived`. This arm pins the SHAPE that keeps the rest
/// of the framework reachable, so a future refactor cannot re-strand a crate
/// the way the first attempt stranded `openapp-paint`:
///
/// 1. The traits live in `openapp-geo` — the zero-dependency bottom of the
///    graph — so every crate that owns a public value type can NAME them.
/// 2. Every crate in `crates/` is CLASSIFIED: it either declares its types in
///    `src/memo_eq_impls.rs`, or it appears in this arm's `NO_IMPLS_FILE` with
///    a written reason. The classification is checked against the crate list
///    on disk, so an unlisted crate is a FAILURE rather than a silent pass —
///    the shape the previous hard-coded include-list did not have, and the
///    reason `openapp-signals`, `openapp-devtools` and `openapp-trace` were
///    each missed by a separate pass over this same tier.
///
/// A band-aid that repairs one crate's types while moving the trait somewhere
/// only half the workspace can reach fails (1); a band-aid that deletes a
/// crate's declarations to "simplify" fails (2); and so does "the finding only
/// named one crate, so I only looked at one crate".
#[test]
fn the_memo_equality_tier_is_declared_where_every_crate_can_reach_it() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .parent()
        .expect("workspace root");

    let geo = std::fs::read_to_string(root.join("crates/openapp-geo/src/memo_eq.rs")).expect(
        "the memo-equality tier must live in openapp-geo — the zero-dependency bottom \
                 of the graph is the only place EVERY value-type-owning crate can name it \
                 (openapp-paint / openapp-icons / openapp-model / openapp-a11y / openapp-net \
                 have no openapp-signals edge, and giving the Layer-5 render backend a Layer-3 \
                 reactive dependency would invert the layering)",
    );
    assert!(
        geo.contains("pub trait ReflexiveEq: Eq"),
        "`ReflexiveEq`'s supertrait must be `Eq`: that is what stops a float-bearing type \
         reaching the marker BY ACCIDENT (`#[derive(Eq)]` rejects a float field), which is the \
         way the marker route would otherwise re-open P1. `Eq` is an UNCHECKED marker, so a \
         hand-written `impl Eq` over an irreflexive `PartialEq` still satisfies the supertrait \
         — the bound makes that a deliberate, greppable contract violation rather than a derive \
         away; it does not make it impossible"
    );
    assert!(
        geo.contains("macro_rules! memo_eq_fields"),
        "the field-wise declaration macro must exist — it is what pins a hand-written composite \
         compare against field drift"
    );
    assert!(
        geo.contains("let Self { $($f: _),+ } = self;"),
        "`memo_eq_fields!` must open with an EXHAUSTIVE destructuring (no `..`): a field added \
         to a struct and not to the macro's list has to be a COMPILE ERROR, not a silently \
         dropped comparison (= an over-suppressing memo = a silently stale subscriber)"
    );

    // openapp-signals re-exports rather than owns, so `openapp_signals::MemoEq`
    // and `openapp::MemoEq` stay the canonical user-facing paths.
    let signals = std::fs::read_to_string(root.join("crates/openapp-signals/src/lib.rs")).unwrap();
    assert!(
        signals.contains("pub use openapp_geo::memo_eq::{MemoEq, ReflexiveEq};"),
        "openapp-signals must re-export the tier it bounds `derived` on"
    );

    // ─── The PARTITION: every workspace crate is classified ────────────────
    //
    // This arm used to be a hard-coded list of crates that MUST declare, and
    // that shape failed three times in a row — `openapp-signals`, then
    // `openapp-devtools`, then `openapp-trace` were each simply absent from
    // it, with no written exclusion, so the gate reported GREEN while their
    // public types sat outside `derived` and an app could not repair them.
    // A list that only says what IS covered can never say what is MISSING;
    // each repair scanned the one crate the finding named and re-shipped the
    // same blind spot.
    //
    // So the classification is now checked against `crates/` ON DISK: every
    // crate directory either ships `src/memo_eq_impls.rs` or appears in
    // `NO_IMPLS_FILE` below with a written reason. A crate added to the
    // workspace later fails this arm until someone classifies it, and a
    // crate REMOVED from the workspace fails it as a stale exclusion.
    //
    // (Only `crates/` is enumerated. `examples/` and `xtask` are applications
    // and build tooling, not framework crates: they own no public API another
    // crate consumes, so nothing there can strand a downstream `derived`.)

    /// `(crate, why it ships no `src/memo_eq_impls.rs`)`.
    ///
    /// Three distinct reasons live here, and the distinction matters: a crate
    /// that CANNOT NAME the trait is a permanent hatch case, while a crate
    /// with NO VALUE TYPES joins the declaring set the moment it grows one.
    const NO_IMPLS_FILE: &[(&str, &str)] = &[
        (
            "openapp-clock",
            "NO PUBLIC VALUE TYPES: Clock is a mutable-domain read handle, ClockOwner is a \
             thread-bound producer and DeadlineRegistration is a cancellation guard; none is \
             PartialEq. Instant/SystemTime are web-time reexports, not owned value types. \
             The owner's web-time-only leaf ruling also forbids an upward geometry edge. \
             Grows an owned value type => review its equality home explicitly.",
        ),
        (
            "openapp-geo",
            "OWNS the tier: `ReflexiveEq` / `MemoEq` / the two macros AND this crate's own \
             `Point`/`Size`/`Rect`/`Insets`/`BoxConstraints`/`Affine`/`Locale`/`WidgetId`/… \
             declarations live in `src/memo_eq.rs` and typed `src/space.rs`, beside their owning tier. A \
             separate impls file would split one story across two.",
        ),
        (
            "openapp-env",
            "CANNOT NAME the traits: a deliberate std + log configuration vocabulary leaf \
             shared by proc macros and build scripts, below geometry. Its Default and SettingKind \
             describe parser policy and the static settings roster, not app-level reactive values. \
             Adding an openapp-geo edge would forbid geometry from reading shared diagnostics. \
             The zero-framework posture is pinned by seam_w611_environment_readers::\
             environment_reader_stays_a_bottom_configuration_leaf and the strict tier-0 DAG arm. \
             env_flag outputs are bool (already MemoEq); derived_with_eq is the explicit hatch \
             if a policy/roster enum is ever needed as a derived output.",
        ),
        (
            "openapp-a11y",
            "CANNOT NAME the traits: a deliberate zero-`openapp`-dependency vocabulary leaf, \
             pinned by `openapp-a11y/tests/spec_red_crates-widgets-spec-scaffold.rs::\
             a11y_is_vocabulary_only_leaf_crate`, which forbids even an `openapp-geo` edge. Its \
             `Ax*` types are AT vocabulary consumed widget-side, not app-level reactive values; \
             `derived_with_eq` is the hatch if one is ever needed.",
        ),
        (
            "openapp-trace",
            "CANNOT NAME the traits: a Layer-0 leaf with no `openapp-geo` edge, and its \
             zero-framework-dependency posture is itself the architecture (CRATES.md Crate 0b; \
             every other crate depends on IT). Adding an `openapp-geo` edge here would \
             permanently forbid the reverse — `openapp-geo` could never emit a trace — which is \
             a real architectural price to pay for one type. That one type is `SpanId`, an \
             opaque observability handle, not an app-level reactive value; `TraceKind` and \
             `OwnedFieldValue` are `#[cfg(feature = \"testing\")]` TestSubscriber types and are \
             out of scope by the test-only-cfg class rule in `openapp_geo::memo_eq`. \
             `derived_with_eq` is the hatch.",
        ),
        (
            "openapp-async",
            "NO PUBLIC VALUE TYPES: `CancelHandle`, `CancelFlag`, `Timer` and `MainThreadProxy` \
             are handles and guards — none is `PartialEq`, so none has an equality to lift into \
             the tier. Grows a value type ⇒ joins the declaring set.",
        ),
        (
            "openapp",
            "NO PUBLIC VALUE TYPES: the umbrella RE-EXPORTS the framework surface (which is why \
             this very test lives here — the umbrella-only app is the consumer that cannot \
             patch a gap). The one type it owns, `WidgetApp`, is the application object, not a \
             value.",
        ),
        (
            "openapp-macros",
            "PROC-MACRO crate: it emits code at compile time and owns no runtime types.",
        ),
        (
            "openapp-i18n-macros",
            "PROC-MACRO crate: it emits code at compile time and owns no runtime types.",
        ),
        (
            "openapp-model-derive",
            "PROC-MACRO crate: it emits code at compile time and owns no runtime types.",
        ),
        (
            "openapp-test-worker",
            "std-only test utility whose only public item is `on_main<R, F>`: its `Job` \
             alias and sender are private, and it owns no public value types. The returned \
             `R` belongs to the caller; this crate has no value-type memo-equality declarations.",
        ),
        (
            "openapp-test-source",
            "dev-dependency-only reader of the workspace's own source for source checks. No \
             app links it, so its types are never the output of a `derived`.",
        ),
        (
            "openapp-widgets-testkit",
            "dev-dependency-only test helper crate (the former openapp-widgets/tests/common): it \
         owns no public value types that flow through a `derived` output — everything it \
         exposes is a test fixture (mock painter, probes, headless harness helpers)",
        ),
    ];

    // `openapp-geo` is excused the FILE, not the DECLARATIONS — pin that its
    // own primitives really are in the tier, so the excuse cannot become a
    // hiding place.
    for decl in [
        "reflexive_eq!(\n    crate::Alignment,",
        "memo_eq_fields!(Size { width, height });",
        "impl MemoEq for crate::Affine",
    ] {
        assert!(
            geo.contains(decl),
            "openapp-geo is excused a `memo_eq_impls.rs` because it declares its own types in \
             `src/memo_eq.rs` — but `{decl}` is not there. The excuse is only valid while the \
             declarations exist."
        );
    }

    let spaces = std::fs::read_to_string(root.join("crates/openapp-geo/src/space.rs")).unwrap();
    assert!(
        typed_geometry_memo_declarations(&spaces),
        "Point<S>/Rect<S> must retain generic, exhaustive MemoEq over both geometric fields"
    );

    let mut on_disk: Vec<String> = std::fs::read_dir(root.join("crates"))
        .expect("crates/ must be readable")
        .map(|e| e.expect("crates/ entry"))
        .filter(|e| e.path().join("Cargo.toml").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    on_disk.sort();
    assert!(
        on_disk.len() > 15,
        "enumerating crates/ found only {} crates — the walk is broken, and a broken walk \
         would make this gate vacuously green",
        on_disk.len()
    );

    for (name, reason) in NO_IMPLS_FILE {
        assert!(
            on_disk.iter().any(|c| c.as_str() == *name),
            "`{name}` is excluded from the memo-equality tier but no longer exists in crates/ — \
             a stale exclusion is how a renamed crate slips back through unclassified"
        );
        assert!(
            reason.len() > 60,
            "`{name}`'s exclusion must carry a WRITTEN reason: the whole failure mode this \
             partition exists to stop is a crate being silently absent"
        );
    }

    for crate_name in &on_disk {
        let excluded = NO_IMPLS_FILE
            .iter()
            .find(|(n, _)| *n == crate_name.as_str());
        let has_file = root
            .join("crates")
            .join(crate_name)
            .join("src/memo_eq_impls.rs")
            .is_file();

        match (excluded, has_file) {
            (None, true) | (Some(_), false) => {}
            (None, false) => panic!(
                "`{crate_name}` is neither declaring nor excluded. If it owns public \
                 `Clone + PartialEq` value types, they are unusable as a `derived` output and an \
                 application CANNOT fix that (the orphan rule forbids an app implementing a \
                 framework trait for a framework type) — add crates/{crate_name}/src/\
                 memo_eq_impls.rs. If it owns none, or cannot name the traits, add it to \
                 NO_IMPLS_FILE in this file WITH THE REASON. Silence is not an answer: an \
                 unlisted crate reading as green is exactly how openapp-signals, \
                 openapp-devtools and openapp-trace were each missed."
            ),
            (Some((_, reason)), true) => panic!(
                "`{crate_name}` ships src/memo_eq_impls.rs but is ALSO listed as not needing one \
                 ({reason}). Drop the exclusion — a contradiction here means the written reason \
                 is no longer true of the crate."
            ),
        }
    }
}

// Typed Point/Rect own their generic implementations beside their declarations.
// Every marker is covered; explicit destructuring keeps the exhaustive-field pin.
fn typed_geometry_memo_declarations(src: &str) -> bool {
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let live = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        // rustfmt's trailing comma when it splits a pattern over lines.
        .replace(", }", " }");
    [
        "impl<S> crate::MemoEq for Point<S>",
        "let Self { x: _, y: _, space: _ } = self;",
        "crate::MemoEq::memo_eq(&self.x, &other.x) && crate::MemoEq::memo_eq(&self.y, &other.y)",
        "impl<S> crate::MemoEq for Rect<S>",
        "let Self { origin: _, size: _ } = self;",
        "crate::MemoEq::memo_eq(&self.origin, &other.origin) && crate::MemoEq::memo_eq(&self.size, &other.size)",
    ].iter().all(|required| live.contains(required))
}
#[test]
fn typed_geometry_memo_pin_rejects_missing_coordinate_and_marker_specific_impl() {
    let src = include_str!("../../../openapp-geo/src/space.rs");
    assert!(typed_geometry_memo_declarations(src));
    for bad in [
        src.replace(
            "impl<S> crate::MemoEq for Point<S>",
            "impl crate::MemoEq for Point<Window>",
        ),
        src.replace("crate::MemoEq::memo_eq(&self.y, &other.y)", "true"),
        src.replace("crate::MemoEq::memo_eq(&self.size, &other.size)", "true"),
        src.lines()
            .map(|line| format!("// {line}\n"))
            .collect::<String>(),
    ] {
        assert!(!typed_geometry_memo_declarations(&bad));
    }
}
