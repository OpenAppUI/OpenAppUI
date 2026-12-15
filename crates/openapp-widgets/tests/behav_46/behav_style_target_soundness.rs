//! **style-one-storage — `supports` is sound in BOTH directions: what a widget
//! accepts moves pixels, what it does not accept it rejects.**
//!
//! The card turns "a style a widget cannot paint" from a silently stored value
//! into a panic at the builder ([`Styleable::supports`] / [`StyleTarget`]). That
//! rule is only worth having if the two answers are honest, so this sweep walks
//! the shared `styleable_roster` × every box target and pins both directions:
//!
//! * **accepted ⇒ visible** — the builder took the declaration, so the declared
//!   sentinel must CHANGE THE PIXELS against the same widget without it. A
//!   widget that accepts a fill it never paints is the old silent-ignore class,
//!   wearing a `supports` that says otherwise.
//! * **rejected ⇒ a panic, and only where `supports` says so** — the builder's
//!   behaviour and the widget's own report cannot disagree; `supports` cannot
//!   become the quiet escape hatch from the sweep (it would have to lie about
//!   a target it then accepts, or reject one it claims).
//! * **the roster is complete** — its case names reconcile with the
//!   `impl Styleable for …` lines in the crate's production source, so a new
//!   styleable widget cannot slip past this sweep by not being listed.
//!
//! The corner radius rides a fill (a radius on an unfilled box paints nothing),
//! and its baseline is a DECLARED SQUARE rather than the widget's stock look: a
//! radius clamps to half the box's shorter side, which on a pill-shaped widget
//! (Badge, Chip) is exactly the stock radius, so a larger declared value would
//! read as "no pixel moved" from a widget that honours it perfectly. Two
//! declared radii ask the real question — does the declared VALUE reach the
//! paint (`styleable_roster::Decl::SquaredBox`).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_signals::Signal;
use openapp_style::{StyleTarget, Theme};
use openapp_widget::Styled;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, container, spacer_of};

use crate::common::on_main;
use crate::styleable_roster::{comparison, roster, Decl};

const WIN: Size = Size {
    width: 300.0,
    height: 220.0,
};

/// The box targets a widget either paints or rejects.
const BOX_TARGETS: [StyleTarget; 6] = [
    StyleTarget::Background,
    StyleTarget::Padding,
    StyleTarget::Border,
    StyleTarget::CornerRadius,
    StyleTarget::Shadow,
    StyleTarget::Outline,
];

/// A backdrop no theme paints, behind the probe: it HUGS the widget, so a
/// declaration that only changes the widget's SIZE (a padding on a widget whose
/// own content draws nothing) still moves pixels.
const BACKDROP: Color = Color::rgb(0x2B, 0xD9, 0x6F);

/// The window's pixels with `build()` mounted on the backdrop, inset from the
/// window edge so a shadow or an outline OUTSIDE the widget's bounds is still
/// in frame.
fn frame(build: impl Fn() -> Box<dyn Widget> + 'static) -> Vec<u8> {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column().child(spacer_of(24.0)).child(
                openapp_widgets::row()
                    .child(spacer_of(24.0))
                    .child(container().background(Paint::Solid(BACKDROP)).body(build())),
            ),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.framebuffer_rgba()
}

/// Build `decl` on `case` inside a build scope (construction is SESSION-ONLY),
/// reporting whether the builder ACCEPTED it — a rejected target panics.
fn accepts(build: fn(&Decl) -> Box<dyn Widget>, decl: &Decl) -> bool {
    let rt = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
    catch_unwind(AssertUnwindSafe(|| {
        let _ = rt.scope_run(|| build(decl));
    }))
    .is_ok()
}

/// Every `impl … Styleable for Name` in the widgets crate's production source.
// Shared test support: each family consumes a different census adapter.
#[allow(dead_code)]
#[path = "../style_support/census_identities.rs"]
pub(crate) mod census_identities;

fn styleable_impls() -> BTreeSet<String> {
    census_identities::styleable()
}

#[test]
fn the_roster_covers_every_styleable_widget() {
    let listed: BTreeSet<String> = roster().iter().map(|c| c.name.to_string()).collect();
    let implemented = styleable_impls();
    assert!(
        implemented.len() > 20,
        "harness control: the source scan found {} `impl Styleable` lines",
        implemented.len()
    );
    let missing: Vec<_> = implemented.difference(&listed).collect();
    let stale: Vec<_> = listed.difference(&implemented).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "the styleable roster must reconcile with the source (no widget exempt by \
         omission):\n  carries the style storage, not in the roster: {missing:?}\n  in \
         the roster, no impl: {stale:?}"
    );
}

#[test]
fn an_accepted_style_target_changes_the_pixels() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        for case in roster() {
            for target in BOX_TARGETS {
                let build = case.build;
                let accepted = accepts(build, &Decl::Box(target));
                if accepted != (case.supports)(target) {
                    offenders.push(format!(
                        "{}: `.{}` was {} although `supports` reports {} — the builder \
                         and the widget's own report disagree",
                        case.name,
                        target.name(),
                        if accepted { "ACCEPTED" } else { "REJECTED" },
                        (case.supports)(target)
                    ));
                    continue;
                }
                if !accepted {
                    continue;
                }
                // A geometry-only target (a padding, a radius) needs a fill
                // under it to show, so it is judged against the fill alone.
                let (baseline_decl, declared_decl) =
                    comparison(target, (case.supports)(StyleTarget::Background));
                let baseline = frame(move || build(&baseline_decl));
                let declared = frame(move || build(&declared_decl));
                if baseline == declared {
                    offenders.push(format!(
                        "{}: `.{}` was ACCEPTED but changed NO pixel — a declaration the \
                         widget stores and never paints (the silent-ignore class \
                         `supports` exists to kill)",
                        case.name,
                        target.name()
                    ));
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "{} unsound `supports` answer(s):\n  {}",
            offenders.len(),
            offenders.join("\n  ")
        );
    });
}

/// Discriminator control: the frame comparison sees a difference when there IS
/// one, and none when the same widget is mounted twice.
#[test]
fn control_the_frame_comparison_is_live() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let case = roster()
            .into_iter()
            .find(|c| c.name == "Container")
            .expect("Container is in the roster");
        let build = case.build;
        assert_eq!(
            frame(move || build(&Decl::Plain)),
            frame(move || build(&Decl::Plain)),
            "the same widget mounted twice must paint the same frame"
        );
        assert_ne!(
            frame(move || build(&Decl::Plain)),
            frame(move || build(&Decl::Box(StyleTarget::Background))),
            "a declared fill must change the frame"
        );
    });
}
