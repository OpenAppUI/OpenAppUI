//! **Bug #1 — one-shot animations freeze their TWEEN frames in the live loop.**
//!
//! One-shot animations (CrossFade, DisclosureGroup, SegmentedControl, Sidebar,
//! Toast) behave subtly differently from the continuous spinner/bar
//! (`behav_bug1_continuous_animation_frozen_live.rs`): their trigger sets a
//! signal, so the FIRST post-trigger frame is `has_pending()`-dirty and paints
//! via the `Soon` arm — the animation track is minted + armed during that paint.
//! But from the SECOND frame on, the armed track makes `about_to_wait` fold to
//! `NextWake::At(_)`, and the platform's `Soon`-only redraw fan-out means the
//! **tween frames never paint**. The user sees the change SNAP to its start
//! state and then jump to the end on some later incidental `Soon`, instead of a
//! smooth transition.
//!
//! This witness drives [`HeadlessHarness::advance_live`] (which paints only when
//! the real platform gate would) over a `crossfade_from` key swap:
//!
//! - the MINT frame paints (the trigger's `Soon`) — asserted GREEN as a sanity
//!   anchor (the swap IS observed today), and
//! - the TWEEN frames DO NOT paint at HEAD (`painted == false`, `wake == At(_)`)
//!   while the fade advances invisibly in the registry — so the assertion that
//!   they SHOULD paint is **RED at HEAD for the right reason**, GREEN only when
//!   Bug #1 is fixed (the fan-out also serves At-wakes that need paint).
//!
//! CrossFade is the representative one-shot here; DisclosureGroup / Segmented /
//! Sidebar / Toast are identical-pattern siblings (their tween frames freeze the
//! same way) — add per-widget siblings alongside this once the fix lands.
//! Held on a branch until then.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp::{crossfade_from, Color, Paint, Signal, WidgetApp};
use openapp::{PaintCtx, Renderable, Widget};
use openapp_platform::app::{App, NextWake};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::TaffyStyleContribution;

// ── Singleton-worker thread pin (signals runtime is main-thread-affine). ──────

use openapp_test_worker::on_main;

// ── Full-viewport fill leaf (mirrors behav_crossfade_fade_progression_animates). ─
struct FillLeaf {
    color: Color,
}
impl Renderable for FillLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp::space::Rect<openapp::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for FillLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FillLeaf"
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill()
                .with_padding(openapp::Insets::default())
                .with_anchor(openapp::Alignment::TopLeft), // sizing-ssot-01 (S1): ordinary fill test double, not a transparent
                                                           // reactive wrapper.
        )
    }
}

fn leaf_for_key(k: &u64) -> FillLeaf {
    FillLeaf {
        color: if *k == 0 {
            Color::rgb(0xFF, 0x00, 0x00)
        } else {
            Color::rgb(0x00, 0xFF, 0x00)
        },
    }
}

const STEP_MS: u64 = 20; // ~15 tween steps across the 300ms Linear fade.
const TWEEN_FRAMES: usize = 8; // sampled well within the fade window.

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug1-live-paint-witness; mechanism=a crossfade_from key swap paints its mint frame (Soon) but its TWEEN frames fold to At and never paint live under advance_live; RED at HEAD (tween painted=false) until Bug #1 is fixed
#[test]
fn crossfade_tween_frames_paint_live() {
    on_main(|| {
        // Reduce-motion OFF — a real (non-instant) fade is scheduled.
        set_reduce_motion_for_test(false);

        let key: Signal<u64> = Signal::new(0u64);
        let app =
            WidgetApp::new_once(|| WidgetApp::root(crossfade_from(key.clone(), leaf_for_key)));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        }; // steady state at key=0 (outgoing).
        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // THE SWAP — enqueues the reactive rebuild that mints + arms the two
        // fade tracks. `tick_n(1)` force-paints the MINT frame (as the existing
        // crossfade witness does) to arm the tracks. In the real app this mint
        // frame paints via the trigger's owner-scoped `Soon`; the headless
        // force-paint is the faithful stand-in (a bare test `key.set` is not
        // owner-attributed, so `window_needs_redraw` would miss it — a harness
        // fidelity detail, not the bug under test). AFTER the mint the fade is
        // ARMED, so from here `window_needs_redraw` is true via the animation
        // itself and no attribution is needed.
        key.set(1);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "fixture guard: after the swap's mint frame the fade must be armed \
             (window_needs_redraw(MAIN)==true via the active fade tracks)"
        );

        // TWEEN frames: the fade tracks are now armed → about_to_wait folds to
        // At → the Soon-only fan-out skips them. Collect the gate outcome.
        let mut tween_painted = 0usize;
        let mut tween_at = 0usize;
        for _ in 0..TWEEN_FRAMES {
            let f = harness.advance_live(Duration::from_millis(STEP_MS));
            if f.painted {
                tween_painted += 1;
            }
            if matches!(f.wake, NextWake::At(_)) {
                tween_at += 1;
            }
        }

        // Anchor (green now AND after the fix): during the fade the window
        // animates, so its wake is the At deadline. Also confirms the fixture
        // actually armed a real (non-instant) fade — a reduce-motion snap would
        // settle immediately and leave no animating tween frames.
        assert!(
            tween_at >= 1,
            "fixture/anchor: at least one tween frame must be an At-wake (the \
             fade is animating); got {tween_at} of {TWEEN_FRAMES}"
        );

        // Bug #1 (RED at HEAD): the tween frames never paint — the fade advances
        // invisibly in the registry and the user sees a snap, not a transition.
        // GREEN when the fix fans request_redraw to At-wakes that need paint.
        assert!(
            tween_painted >= 1,
            "BUG #1: NONE of the {TWEEN_FRAMES} cross-fade TWEEN frames paint live \
             (all painted=false; the fade is frozen mid-transition) — the swap \
             snaps instead of fading. GREEN when the fix serves At-wakes that need \
             paint."
        );
    });
}
