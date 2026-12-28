//! §3.4 Painter-trait CONFORMANCE — STATE MANAGEMENT.
//!
//! ARCHITECTURE.md §3.4 (`docs/ARCHITECTURE.md:592–699`) is the NORMATIVE
//! spec. These tests assert the DOC-CLAIMED contract for the state-stack
//! surface of the `Painter` trait: `save`/`restore`, the generic
//! `with_save<R>`, and object-safety (`&mut dyn Painter`).
//!
//! Every test asserts the documented BEHAVIOR through the closest
//! compiling API rather than rubber-stamping whatever the code returns.
//! No `skia` feature is needed — the trait surface is feature-independent.
//!
//! ## Retirement of the `enter_save`/`SaveScope` hatch
//!
//! The former `enter_save() -> SaveScope` RAII extension method — and the
//! `SaveScope` guard type it returned — were DELETED (owner-ruled). Their
//! only `SaveScope` constructor was crate-private, so no external
//! `impl Painter` could ever return a real guard: every impl had to stub it
//! `unreachable!()`, a dead mispairing trap with zero production consumers.
//! The surviving blessed path is the hand-paired `save`/`restore` (or, on
//! sized impls, the `with_save` closure). The retirement itself is pinned by
//! `crates/openapp-paint/tests/misc_2/retire_s3_34_savescope_enter_save_hatch.rs`;
//! the state-stack BALANCE those primitives enforce is pinned here.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::{Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};

// ───────────────────────────────────────────────────────────────────
// SOURCE-PRESENCE helpers (copied verbatim from the AP#15 precedent
// crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs),
// plus a line-comment stripper so a doc-comment containing the literal
// signature cannot false-green the scan.
// ───────────────────────────────────────────────────────────────────

/// Reads a file relative to this crate's manifest dir (crates/openapp-paint).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to formatting/line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Drop every line whose trimmed start is `//` (line-comments + doc-comments)
/// so a comment quoting the spec literal cannot false-green a `contains` scan.
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// ───────────────────────────────────────────────────────────────────
// A test painter that records save/restore depth + an ordered event log
// so the documented state-stack contract can be asserted behaviorally.
// ───────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
enum Ev {
    Save,
    Restore,
}

struct DepthPainter {
    depth: i32,
    /// Max depth ever reached — proves `save` actually pushed before `f`.
    max_depth: i32,
    log: Vec<Ev>,
}

impl DepthPainter {
    fn new() -> Self {
        Self {
            depth: 0,
            max_depth: 0,
            log: Vec::new(),
        }
    }
}

impl openapp_paint::PainterSealForTest for DepthPainter {}
impl Painter for DepthPainter {
    fn save(&mut self) {
        self.depth += 1;
        self.max_depth = self.max_depth.max(self.depth);
        self.log.push(Ev::Save);
    }
    fn restore(&mut self) {
        self.depth -= 1;
        self.log.push(Ev::Restore);
    }
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// A trivial Paragraph so we can witness object-safe coercions below.
struct ZeroParagraph;
impl openapp_paint::__private::ParagraphSeal for ZeroParagraph {}
impl Paragraph for ZeroParagraph {
    fn intrinsic_size(&self) -> Size {
        Size::default()
    }
    fn record(&self, _: &mut openapp_paint::ParagraphRecorder) {}
}

// ===================================================================
// CONFORMANT — save/restore are the manual stack-push/pop primitives.
// ARCH §3.4:599–600.
// ===================================================================

/// PINS: `fn save(&mut self)` + `fn restore(&mut self)` — the manual
/// state-stack primitives (ARCH §3.4:599–600). A balanced save→restore
/// returns to depth 0; an extra save raises depth. GREEN: code conforms.
#[test]
fn save_then_restore_round_trips_depth() {
    let mut p = DepthPainter::new();
    assert_eq!(p.depth, 0, "fresh painter starts at stack depth 0");

    p.save();
    assert_eq!(p.depth, 1, "save() must push exactly one stack frame");

    p.restore();
    assert_eq!(
        p.depth, 0,
        "restore() must pop exactly one frame (paired with save)"
    );

    assert_eq!(p.log, vec![Ev::Save, Ev::Restore]);
}

// ===================================================================
// Painter has no enter_save() / SaveScope.
//
// The two DepthPainter/SharedDepthPainter impls in this file `impl Painter`
// with NO `enter_save` arm and still compile, which is only possible because
// the trait does not require the method. The pin below cross-checks that
// against the source-presence absence certificate in
// `retire_s3_34_savescope_enter_save_hatch.rs`.
// ===================================================================

/// **§3.4 — an external `impl Painter` has no `enter_save`/`SaveScope` hatch
/// to stub.** `DepthPainter` above (an external-style `impl Painter`)
/// declares NO `enter_save`, and the comment-stripped `src/painter.rs`
/// contains neither `fn enter_save` nor `struct SaveScope`. It would go RED (AP#18 revert-replay) if the
/// trait re-grew the required method. Cross-ref
/// `retire_s3_34_savescope_enter_save_hatch.rs` for the full absence set.
#[test]
fn enter_save_hatch_is_retired_not_required() {
    let src = read_crate_source("src/painter.rs");
    let code = strip_line_comments(&src);
    let norm = normalize_ws(&code);
    // The trait no longer declares the method — no impl (external or in-crate)
    // is forced to provide it. `DepthPainter`'s successful `impl Painter`
    // (with no `enter_save` arm) is the compile-time corroboration.
    assert!(
        !norm.contains("fn enter_save"),
        "the `enter_save` hatch is retired: src/painter.rs must declare no \
         `fn enter_save` (trait method or in-file impl). An external-style \
         `impl Painter` (DepthPainter, above) must compile without one."
    );
    // The guard type it returned is gone too, so nothing can be forced to
    // construct it.
    assert!(
        !norm.contains("struct SaveScope"),
        "the `SaveScope` guard type is retired: src/painter.rs must declare no \
         `struct SaveScope` — external impls are no longer expected to build \
         (and could never build) the crate-private guard."
    );
}

// ===================================================================
// CONFORMANT — with_save<R>: generic convenience that brackets `f` in
// save/restore and returns f's value. ARCH §3.4:606–614.
//
// The impl (painter.rs `with_save`) is `save(); let r = f(self);
// restore(); r`. We assert the OBSERVABLE contract the doc promises —
// save brackets f, f's value is returned, the stack is balanced.
// ===================================================================

/// PINS: `fn with_save<R>(&mut self, f) -> R where Self: Sized` —
/// brackets `f` in a save/restore pair and forwards `f`'s return value
/// (ARCH §3.4:606–614). GREEN: behaviorally conformant (the literal
/// spec body is uncompilable pseudo-code; the contract is what's pinned).
#[test]
fn with_save_brackets_f_and_returns_its_value() {
    let mut p = DepthPainter::new();

    let result: u32 = p.with_save(|inner| {
        // `f` runs with exactly one extra save live. Prove the save
        // already happened by recording the depth as observed by `f`.
        assert_eq!(inner.depth, 1, "with_save must save() before calling f");
        42
    });

    assert_eq!(result, 42, "with_save must forward f's return value");
    assert_eq!(p.depth, 0, "with_save must restore() after f returns");
    assert_eq!(
        p.log,
        vec![Ev::Save, Ev::Restore],
        "with_save logs Save before f, Restore after"
    );
    assert_eq!(p.max_depth, 1, "f saw depth 1 — the bracket save was live");
}

// ===================================================================
// CONFORMANT — object safety. ARCH §3.4:602–603: "Non-generic so the
// trait stays object-safe (`&dyn Painter`)". The `where Self: Sized`
// bound on with_save is what preserves this. We witness the documented
// property: Painter coerces to `&mut dyn Painter` and `Box<dyn Painter>`,
// and the non-generic methods are callable through the trait object.
// ===================================================================

/// PINS: object safety of `Painter` (ARCH §3.4:602–603). The doc claims
/// `&dyn Painter` works; this compiles+runs the coercion and drives the
/// state stack through the trait object. If a future maker dropped the
/// `where Self: Sized` on `with_save`, this file would FAIL TO COMPILE —
/// documented exact compile-fail form below. GREEN while object-safe.
//
// EXACT COMPILE-FAIL FORM (if object-safety regresses): the line
//   `let dynp: &mut dyn Painter = &mut p;`
// emits E0038 "the trait `Painter` cannot be made into an object" with a
// note pointing at the generic method that lost its `Self: Sized` bound.
#[test]
fn painter_is_object_safe_and_drives_stack_through_dyn() {
    let mut p = DepthPainter::new();

    let dynp: &mut dyn Painter = &mut p; // load-bearing coercion
                                         // Hand-paired save/restore through the trait object — the blessed
                                         // bracketing path now that the `enter_save`/`SaveScope` hatch is retired.
    dynp.save();
    dynp.restore();
    // draw_paragraph_cached is the P1.9.3 default method whose
    // `Arc<dyn Paragraph>` arg keeps the trait object-safe.
    let para: std::sync::Arc<dyn Paragraph> = std::sync::Arc::new(ZeroParagraph);
    dynp.draw_paragraph_cached(para, openapp_geo::space::Point::new(0.0, 0.0));

    assert_eq!(p.depth, 0, "all dyn-dispatched save/restore pairs balanced");
}

/// PINS: `Box<dyn Painter>` ownership form of object safety
/// (ARCH §3.4:602–603 + painter.rs:37–38 doctest). GREEN.
///
/// A `Box<dyn Painter>` erases the concrete type, so `.depth` can't be read
/// back by downcast. Instead the painter records its state into SHARED interior
/// state (`Rc<RefCell<..>>`) the test still holds a handle to — so the dyn-
/// dispatched `save`/`translate`/`restore` calls have an observable OUTCOME we
/// can assert, not merely an implicit "no panic == success".
#[test]
fn painter_boxes_as_trait_object() {
    use std::cell::RefCell;
    use std::rc::Rc;

    /// State observable from OUTSIDE the boxed trait object.
    #[derive(Default)]
    struct State {
        depth: i32,
        max_depth: i32,
        log: Vec<Ev>,
        translated: bool,
    }

    struct SharedDepthPainter {
        state: Rc<RefCell<State>>,
    }

    impl openapp_paint::PainterSealForTest for SharedDepthPainter {}
    impl Painter for SharedDepthPainter {
        fn save(&mut self) {
            let mut s = self.state.borrow_mut();
            s.depth += 1;
            s.max_depth = s.max_depth.max(s.depth);
            s.log.push(Ev::Save);
        }
        fn restore(&mut self) {
            let mut s = self.state.borrow_mut();
            s.depth -= 1;
            s.log.push(Ev::Restore);
        }
        fn translate(&mut self, _: f32, _: f32) {
            self.state.borrow_mut().translated = true;
        }
        fn scale(&mut self, _: f32, _: f32) {}
        fn rotate(&mut self, _: f32) {}
        fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
        fn clip_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
        ) {
        }
        fn fill_rect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: &Paint,
        ) {
        }
        fn fill_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
            _: &Paint,
        ) {
        }
        fn stroke_rect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: &Paint,
            _: &Stroke,
        ) {
        }
        fn stroke_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
            _: &Paint,
            _: &Stroke,
        ) {
        }
        fn fill_path(&mut self, _: &Path, _: &Paint) {}
        fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
        fn fill_circle(
            &mut self,
            _: openapp_geo::space::Point<openapp_geo::space::Committed>,
            _: f32,
            _: &Paint,
        ) {
        }
        fn draw_paragraph(
            &mut self,
            _: &dyn Paragraph,
            _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        ) {
        }
        fn draw_image(
            &mut self,
            _: &Image,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
        fn push_layer(&mut self, _: f32) {}
        fn pop_layer(&mut self) {}
        fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
    }

    let state = Rc::new(RefCell::new(State::default()));
    let mut boxed: Box<dyn Painter> = Box::new(SharedDepthPainter {
        state: state.clone(),
    });

    // Drive the state stack THROUGH the boxed trait object.
    boxed.save();
    boxed.translate(1.0, 2.0);
    boxed.restore();
    drop(boxed); // release the borrow so we can read the shared state

    // The dyn-dispatched calls actually reached the concrete impl AND balanced:
    let s = state.borrow();
    assert_eq!(
        s.depth, 0,
        "save/restore through Box<dyn Painter> must balance to depth 0"
    );
    assert_eq!(
        s.max_depth, 1,
        "the boxed save() actually pushed a frame (depth reached 1)"
    );
    assert!(
        s.translated,
        "translate() dispatched through the trait object reached the impl"
    );
    assert_eq!(
        s.log,
        vec![Ev::Save, Ev::Restore],
        "object-safe dispatch preserved the save-before-restore order"
    );
}

// ===================================================================
// CONFORMANT (behavioral) — hand-paired `save()`/`restore()` on the real
// `SkiaPainter` balance the canvas save-count. ARCH §3.4:599–604.
//
// The `enter_save`/`SaveScope` RAII hatch is retired; the blessed bracketing
// path is the manual `save()`/`restore()` pair. We witness the pair through a
// real in-crate `SkiaPainter`: `save()` raises the canvas save count by one,
// and the paired `restore()` returns it to entry. This greens because the
// primitives are conformant; it goes RED (AP#18 revert-replay) if `restore()`
// stops popping the save. Gated behind `skia` — `SkiaPainter` only exists there.
// ===================================================================

#[cfg(feature = "skia")]
mod skia_gated {
    use openapp_paint::test_support::build_test_painter;
    use openapp_paint::Painter;
    use skia_safe::{surfaces, ImageInfo};

    /// PINS: hand-paired `save()`/`restore()` balance the canvas save-count
    /// (ARCH §3.4:599–604). Behavioral witness via the in-crate `SkiaPainter`:
    /// `save()` pushes one save (canvas save count +1); the paired `restore()`
    /// pops it back to entry. (This is the surviving contract that the retired
    /// `enter_save`/`SaveScope` guard used to ride on.)
    #[test]
    fn save_restore_balances_painter_save_count() {
        const W: i32 = 8;
        const H: i32 = 8;
        let info = ImageInfo::new_n32_premul((W, H), None);
        let surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
        let mut painter = build_test_painter(surface);

        // Entry save count, read through a transient escape-hatch scope.
        let entry = {
            painter
                .native_geometry_for_test()
                .expect("actual test backend")
                .save_count
        };

        // Hand-paired save()/restore(): save() raises the count, restore()
        // brings it back to entry.
        painter.save();
        painter.restore();

        // After the paired restore(), the count must be back at entry.
        let after = {
            painter
                .native_geometry_for_test()
                .expect("actual test backend")
                .save_count
        };
        assert_eq!(
            after, entry,
            "ARCH §3.4:599–604: restore() must pop the save that save() pushed \
             (entry {entry}, observed {after} after the paired restore). GOES \
             RED if restore() stops popping the save."
        );
    }

    /// Defensive companion: a `save()` raises the canvas save count above
    /// entry and the paired `restore()` returns it — proving the
    /// `SkiaPainter` save/restore primitives are REAL (not no-ops). Together
    /// with `save_restore_balances_painter_save_count` this pins the full
    /// hand-paired save/restore balance contract (ARCH §3.4:599–604) — the
    /// restore above is undoing genuine work.
    #[test]
    fn skia_painter_save_raises_and_restore_lowers_count() {
        const W: i32 = 8;
        const H: i32 = 8;
        let info = ImageInfo::new_n32_premul((W, H), None);
        let surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
        let mut painter = build_test_painter(surface);

        let entry = {
            painter
                .native_geometry_for_test()
                .expect("actual test backend")
                .save_count
        };

        painter.save();
        let mid = {
            painter
                .native_geometry_for_test()
                .expect("actual test backend")
                .save_count
        };
        assert!(
            mid > entry,
            "save() must raise the canvas save count (entry {entry}, mid {mid})"
        );

        painter.restore();
        let back = {
            painter
                .native_geometry_for_test()
                .expect("actual test backend")
                .save_count
        };
        assert_eq!(
            back, entry,
            "restore() must return the canvas save count to entry ({entry}); \
             observed {back}. This is the real primitive the hand-paired \
             save/restore contract rides on."
        );
    }
}
