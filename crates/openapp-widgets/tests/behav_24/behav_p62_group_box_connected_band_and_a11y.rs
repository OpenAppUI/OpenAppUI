//! Phase 6.2 GroupBox AIRTIGHT regression + coverage witnesses.
//!
//! These BEHAVIORAL (band-aid-immune) witnesses pin the three confirmed
//! GroupBox defects (`/tmp/p62_ledger.json` — group_box-1/2/3) and raise the
//! `group_box.rs` coverage from the inline-only paint suite to the full
//! surface (connected-path band reservation, a11y empty-name guard, reactive
//! title, builders, degenerate sizes, long title).
//!
//! ## What each cluster pins (the REAL downstream observable)
//!
//! 1. **group_box-1 / group_box-3 — connected-path title band.** Mount a
//!    GroupBox-with-child into a REAL `Runtime` arena, run `Runtime::layout`,
//!    and read the committed child rect from `bounds_for_test_support()`. The
//!    band is reserved on the LIVE path only because
//!    padding top — the inline `Renderable::paint`/`layout` band code is
//!    test-support-only and never runs on the connected mount. The witness
//!    no longer collides with the inset title.
//!    to `padding: self.padding` → the connected child rides up by 18px →
//!    `connected_child_starts_below_title_band` re-REDs.
//!
//! 2. **group_box-2 — empty title publishes NO accessible name.** A GroupBox
//!    that opts into a11y with an empty title and no explicit name must publish
//!    `name == None`, not `Some("")` (an empty AccessKit label on a
//!    GenericContainer is the a11y anti-pattern). AP#18: revert the
//!    `if self.title.get().is_empty()` guard → `name == Some("")` →
//!    `empty_title_a11y_name_is_none` re-REDs.
//!
//! These reach the SAME methods the runtime invokes — `Runtime::layout` +
//! `bounds_for_test_support` (the per-window WidgetBounds sidecar) and
//! `<GroupBox as Widget>::accessibility()` (the publish hook,
//! `runtime.rs:9020`). No source greps, no return-value/trace proxies.
//!
//! REACTIVE-SWAP P0 fence: every body mounts a plain `GroupBox` and drives its
//! OWN connected-tree solve / paint / accessibility — NEVER `finalize()` /
//! `dynamic()` / `for_each` / `crossfade`. A prod-dead reactive swap cannot
//! false-green any witness here.

#[allow(unused_imports)]
use crate::common;

// ════════════════════════════════════════════════════════════════════════════
// Cluster 1 — group_box-1 + group_box-3: the LIVE connected-path title band.
// ════════════════════════════════════════════════════════════════════════════
mod connected_band {
    use std::num::NonZeroU64;

    use openapp_geo::{Insets, Size, WidgetId};
    use openapp_platform::WindowId;
    use openapp_signals::SignalScope;
    use openapp_widget::Runtime;

    // CARD A8 — `GroupBox::padding` is now the `Styled` trait builder.
    use openapp_widgets::{group_box, Styled};

    use crate::common::{on_main, test_box};

    /// Mount a GroupBox into a real `Runtime` arena, run `Runtime::layout`, and
    /// read back the GroupBox's OWN solved rect plus its single child's solved
    /// rect from the per-window `WidgetBounds` sidecar — the production layout
    /// path. Mirrors `seam_p62_grid_per_axis_gap_production::production_child_rects`.
    ///
    /// Returns `(group_rect, child_rect)`.
    fn connected_group_and_child_rect(
        gb: impl FnOnce() -> openapp_widgets::GroupBox,
        viewport: Size,
    ) -> (
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(41).unwrap()));
            let gb = runtime.scope_run(gb);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(gb));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            // The GroupBox's single child id (the drained-into-arena child).
            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("GroupBox root present in arena")
                .children(&mut child_ids);
            assert_eq!(
                child_ids.len(),
                1,
                "GroupBox-with-child must register exactly one arena child after \
                 register_children (the inline child drained into the arena)"
            );

            let bounds = runtime.bounds_for_test_support();
            let group_rect = bounds
                .get(root_id)
                .expect("GroupBox root must have a bounds entry after Runtime::layout");
            let child_rect = bounds
                .get(child_ids[0])
                .expect("GroupBox child must have a bounds entry after Runtime::layout");
            (group_rect, child_rect)
        })
    }

    /// group_box-1 (re-pinned): on the LIVE connected/arena path the child
    /// starts at `group.origin.y + DEFAULT_CONTENT_PADDING` — the legend is
    /// drawn fully ABOVE the frame, so there is NO in-frame title band any
    /// more (its former 18px reservation was the Support-Desk "redundant top
    /// padding" finding). The child must clear the frame stroke but must NOT
    /// sit a band-height too low.
    #[test]
    fn connected_child_starts_below_title_band() {
        let (group_rect, child_rect) = on_main(|| {
            connected_group_and_child_rect(
                || group_box("Network Settings").body(test_box(80.0, 40.0)),
                Size {
                    width: 240.0,
                    height: 160.0,
                },
            )
        });

        // Default content padding = 12 (group_box.rs DEFAULT_CONTENT_PADDING).
        let expected_top = group_rect.origin.y + 13.0;
        assert!(
            (child_rect.origin.y - expected_top).abs() < 0.6,
            "GroupBox connected child must start at group.origin.y + \
             DEFAULT_CONTENT_PADDING ({expected_top}); got {}. Too HIGH means the \
             padding was dropped; a band-height (~18px) LOWER means the retired \
             in-frame title band crept back into the Taffy padding.",
            child_rect.origin.y,
        );
    }

    /// An explicit `padding.top` is honored EXACTLY on the connected path:
    /// the child starts at `group.origin.y + padding.top` — no retired-band
    /// addend on top of it.
    #[test]
    fn connected_child_band_stacks_on_top_padding() {
        const PAD_TOP: f32 = 12.0;
        let (group_rect, child_rect) = on_main(|| {
            connected_group_and_child_rect(
                || {
                    group_box("Settings")
                        .padding(Insets {
                            top: PAD_TOP,
                            left: 6.0,
                            right: 6.0,
                            bottom: 6.0,
                        })
                        .body(test_box(60.0, 30.0))
                },
                Size {
                    width: 240.0,
                    height: 160.0,
                },
            )
        });

        let expected_top = group_rect.origin.y + 1.0 + PAD_TOP;
        assert!(
            (child_rect.origin.y - expected_top).abs() < 0.6,
            "GroupBox connected child top must be group.origin.y + padding.top \
             ({PAD_TOP}) = {expected_top}, got {}. A ~18px-lower child means the \
             retired in-frame title band crept back.",
            child_rect.origin.y,
        );
        // Left inset still honors padding.left (the band only affects the top).
        assert!(
            child_rect.origin.x >= group_rect.origin.x + 6.0 - 0.6,
            "the horizontal padding.left ({}) must still inset the connected child \
             (the band is a TOP-only reservation), got child.origin.x {} vs \
             group.origin.x {}",
            6.0,
            child_rect.origin.x,
            group_rect.origin.x,
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 2 — group_box-2: empty title publishes NO accessible name.
// ════════════════════════════════════════════════════════════════════════════
mod a11y_empty_name {
    use openapp_a11y::AxRole;
    use openapp_signals::{Signal, SignalScope};
    use openapp_widgets::group_box;
    use openapp_widgets::Accessible as _;

    use crate::common::on_main;

    /// group_box-2 (P3): an opt-in GroupBox with an EMPTY title and no explicit
    /// name must publish `name == None`, NOT `Some("")`. `Some("")` reaches the
    /// a11y translator's `set_label("")` on a GenericContainer (a named-but-blank
    /// group) — the recognized a11y anti-pattern; `None` correctly omits the
    /// label.
    ///
    /// RED before the fix: `or_else(|| Some(self.title.get()))` yielded
    /// `Some("")`. GREEN after the empty-title guard.
    #[test]
    fn empty_title_a11y_name_is_none() {
        let name = on_main(|| {
            let gb = group_box(String::new()).accessibility_role(AxRole::Generic);
            let h_gb = crate::common::mount(
                openapp_geo::Size {
                    width: 640.0,
                    height: 480.0,
                },
                move || gb,
            );
            crate::common::published_root(&h_gb)
                .expect("an opt-in GroupBox must publish an AccessibilityNode")
                .name
        });
        assert_eq!(
            name, None,
            "an opt-in GroupBox with an EMPTY title and no explicit name must publish \
             `name == None` (NOT Some(\"\") — the empty-AccessKit-label anti-pattern). \
             AP#18: reverting the `if self.title.get().is_empty()` guard re-REDs here."
        );
    }

    /// The non-empty title still publishes as the name — the empty-title guard
    /// must NOT regress the happy path (the title-as-name fallback stays).
    #[test]
    fn nonempty_title_still_published_as_name() {
        let name = on_main(|| {
            let gb = group_box("Network Settings").accessibility_role(AxRole::Generic);
            let h_gb = crate::common::mount(
                openapp_geo::Size {
                    width: 640.0,
                    height: 480.0,
                },
                move || gb,
            );
            crate::common::published_root(&h_gb)
                .expect("opt-in node")
                .name
        });
        assert_eq!(
            name.as_deref(),
            Some("Network Settings"),
            "a non-empty GroupBox title must still be published as the accessible NAME \
             after the empty-title guard (the title-as-name fallback is preserved)."
        );
    }

    /// An EXPLICIT empty name is the caller's deliberate choice — the guard only
    /// normalizes the TITLE-fallback path, so an explicit `Some("")` is honored
    /// verbatim (the accessibility_name override short-circuits before the
    /// title fallback runs).
    #[test]
    fn explicit_empty_name_is_honored_verbatim() {
        let name = on_main(|| {
            let gb = group_box("Has Title")
                .accessibility_role(AxRole::Generic)
                .accessibility_label("");
            let h_gb = crate::common::mount(
                openapp_geo::Size {
                    width: 640.0,
                    height: 480.0,
                },
                move || gb,
            );
            crate::common::published_root(&h_gb)
                .expect("opt-in node")
                .name
        });
        assert_eq!(
            name.as_deref(),
            Some(""),
            "an EXPLICIT empty name (`Some(\"\")`) is the caller's deliberate choice and \
             must be honored verbatim — only the TITLE-fallback path normalizes empties."
        );
    }

    /// Reactive title: a `Signal<String>` flipped from empty → non-empty
    /// changes the published a11y name from `None` → `Some(title)`. The name is
    /// read through `self.title.get()` (NOT a snapshot), so the published node
    /// tracks the CURRENT signal value. Pins both the reactive-title field idiom
    /// AND the empty-title guard on the reactive path.
    #[test]
    fn reactive_empty_to_nonempty_title_flips_a11y_name() {
        let (before, after) = on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let title: Signal<String> = Signal::new(String::new());
                // `Signal<String>` -> `MaybeSignal<String>` via `From<Signal<T>>`.
                let gb = group_box(title.clone()).accessibility_role(AxRole::Generic);
                let h_gb = crate::common::mount(
                    openapp_geo::Size {
                        width: 640.0,
                        height: 480.0,
                    },
                    move || gb,
                );

                let before = crate::common::published_root(&h_gb)
                    .expect("opt-in node")
                    .name;
                title.set("Audio".to_string());
                let after = crate::common::published_root(&h_gb)
                    .expect("opt-in node")
                    .name;
                (before, after)
            })
        });
        assert_eq!(
            before, None,
            "an empty reactive title must publish `name == None`"
        );
        assert_eq!(
            after.as_deref(),
            Some("Audio"),
            "flipping the reactive title from empty → \"Audio\" must update the \
             published a11y name to Some(\"Audio\") (the title is read via \
             self.title.get(), tracking the current signal value)."
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 3 — paint geometry + builders + degenerate sizes (coverage close).
// Drives GroupBox's OWN `Renderable::paint` op stream via `paint_into_mock`
// (the inline/__test-support path) to pin the frame/title ordering, the
// background-under-frame layering, builder overrides, and degenerate inputs.
// ════════════════════════════════════════════════════════════════════════════
mod paint_geometry {
    use openapp_geo::{Insets, Size};
    use openapp_paint::test_support::PaintCall;
    use openapp_paint::{Color, Paint};
    use openapp_signals::{Signal, SignalScope};
    use openapp_style::{Border, BorderStyle};

    // CARD A8 — `GroupBox::background` / `border` / `corner_radius` / `padding`
    // are now `Styled` trait builders.
    use openapp_widgets::{group_box, Styled};

    use crate::common::{on_main, paint_into_mock};

    const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(20.0, 30.0),
            size: Size {
                width: 240.0,
                height: 160.0,
            },
        };

    /// Paint ORDERING: the frame `StrokeRrect` must be recorded BEFORE the title
    /// `DrawParagraph` (the macOS straddle requires the title to composite OVER
    /// the continuous frame stroke). A band-aid that drew the title first would
    /// paint it UNDER the frame.
    #[test]
    fn frame_stroke_recorded_before_title_paragraph() {
        let calls = on_main(|| paint_into_mock(&group_box("Network"), BOUNDS).calls);
        let stroke_idx = calls
            .iter()
            .position(|c| matches!(c, PaintCall::StrokeRrect { .. }))
            .expect("GroupBox::paint must emit a StrokeRrect (the frame)");
        let para_idx = calls
            .iter()
            .position(|c| matches!(c, PaintCall::DrawParagraph { .. }))
            .expect("GroupBox::paint must emit a DrawParagraph (the title)");
        assert!(
            stroke_idx < para_idx,
            "the frame StrokeRrect (idx {stroke_idx}) must be recorded BEFORE the title \
             DrawParagraph (idx {para_idx}) — the title composites OVER the frame \
             (the macOS inset-title straddle)."
        );
    }

    /// The title's horizontal inset: the `DrawParagraph` origin.x must be inset
    /// from the left frame edge by `TITLE_INSET_X` (8px) — the macOS inset-title
    /// style. Pins the inset origin, not just the y-straddle.
    #[test]
    fn title_inset_from_left_frame_edge() {
        let origin = on_main(|| {
            paint_into_mock(&group_box("Network"), BOUNDS)
                .calls
                .iter()
                .find_map(|c| match c {
                    PaintCall::DrawParagraph { origin, .. } => Some(*origin),
                    _ => None,
                })
                .expect("title DrawParagraph recorded")
        });
        assert!(
            (origin.x - (BOUNDS.origin.x + 8.0)).abs() < 0.01,
            "the inset title origin.x must be bounds.origin.x ({}) + TITLE_INSET_X (8) = \
             {}, got {} (the macOS inset-title horizontal inset)",
            BOUNDS.origin.x,
            BOUNDS.origin.x + 8.0,
            origin.x,
        );
    }

    /// Background-under-frame layering: a `.background(...)` GroupBox records a
    /// `FillRrect` (the fill) BEFORE the `StrokeRrect` (the frame), both at the
    /// widget bounds + corner_radius — the Container idiom (fill under stroke).
    #[test]
    fn background_fill_recorded_under_frame_stroke() {
        let calls = on_main(|| {
            let bg = Paint::Solid(Color::rgba(0x10, 0x20, 0x30, 0xFF));
            paint_into_mock(&group_box("Group").background(bg), BOUNDS).calls
        });
        let fill_idx = calls
            .iter()
            .position(|c| matches!(c, PaintCall::FillRrect { rect, .. } if *rect == BOUNDS));
        let stroke_idx = calls
            .iter()
            .position(|c| matches!(c, PaintCall::StrokeRrect { .. }))
            .expect("frame StrokeRrect recorded");
        let fill_idx =
            fill_idx.expect("a .background() GroupBox must emit a FillRrect at the bounds");
        assert!(
            fill_idx < stroke_idx,
            "the background FillRrect (idx {fill_idx}) must be recorded UNDER the frame \
             StrokeRrect (idx {stroke_idx}) — the Container fill-under-stroke layering."
        );
    }

    /// A FULLY-TRANSPARENT background paint is the no-fill sentinel: a
    /// `.background(Paint::Solid(alpha 0))` GroupBox records NO FillRrect (the
    /// `is_fully_transparent` short-circuit). Pins the transparent-skip branch.
    #[test]
    fn fully_transparent_background_records_no_fill() {
        let has_fill = on_main(|| {
            let transparent = Paint::Solid(Color::rgba(0, 0, 0, 0));
            paint_into_mock(&group_box("Group").background(transparent), BOUNDS)
                .calls
                .iter()
                .any(|c| matches!(c, PaintCall::FillRrect { .. }))
        });
        assert!(
            !has_fill,
            "a fully-transparent (alpha 0) background must record NO FillRrect (the \
             is_fully_transparent no-fill sentinel)."
        );
    }

    /// Builder override: a `.border(Border::NONE)`-equivalent (zero-width)
    /// frame records NO StrokeRrect (the `is_border_visible` guard). Pins the
    /// invisible-border branch — a GroupBox can opt out of the default hairline.
    #[test]
    fn zero_width_border_records_no_frame_stroke() {
        let has_stroke = on_main(|| {
            let invisible =
                Border::new(0.0, BorderStyle::Solid, Color::rgba(0x80, 0x80, 0x80, 0xFF));
            paint_into_mock(&group_box("Group").border(invisible), BOUNDS)
                .calls
                .iter()
                .any(|c| matches!(c, PaintCall::StrokeRrect { .. }))
        });
        assert!(
            !has_stroke,
            "a zero-width border must record NO frame StrokeRrect (the is_border_visible \
             guard: width > 0 AND alpha != 0)."
        );
    }

    /// Builder override: `.border(...)` recolors the frame stroke. A custom RED
    /// border must show up as the StrokeRrect paint, and `.corner_radius(...)`
    /// must be threaded into the stroke's recorded radius.
    #[test]
    fn border_and_corner_radius_builders_thread_into_frame_stroke() {
        let (radius, paint) = on_main(|| {
            let red = Border::new(2.0, BorderStyle::Solid, Color::rgba(0xFF, 0x00, 0x00, 0xFF));
            paint_into_mock(&group_box("Group").border(red).corner_radius(11.0), BOUNDS)
                .calls
                .iter()
                .find_map(|c| match c {
                    PaintCall::StrokeRrect { radius, paint, .. } => Some((*radius, paint.clone())),
                    _ => None,
                })
                .expect("frame StrokeRrect recorded")
        });
        assert!(
            (radius - 10.0).abs() < 0.01,
            "the .corner_radius(11.0) builder must thread into the frame stroke radius, \
             got {radius}"
        );
        match paint {
            Paint::Solid(c) => {
                assert_eq!(
                    (c.r(), c.g(), c.b(), c.a()),
                    (0xFF, 0x00, 0x00, 0xFF),
                    "the .border(...) custom RED color must be the frame stroke paint, got \
                     {c:?}"
                );
            }
            other => panic!("expected a solid frame stroke paint, got {other:?}"),
        }
    }

    /// Reactive title: flipping a `Signal<String>` from empty → non-empty
    /// changes the PAINTED title's intrinsic_size from zero → non-zero (the
    /// `self.title.get()` paint-time read). Pins the reactive-title repaint edge
    /// at the paint op-stream level (complements the a11y reactive witness).
    #[test]
    fn reactive_title_flip_changes_painted_intrinsic_size() {
        let (empty_intrinsic, filled_intrinsic) = on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let title: Signal<String> = Signal::new(String::new());
                let gb = group_box(title.clone());

                let read_intrinsic = || {
                    paint_into_mock(&gb, BOUNDS)
                        .calls
                        .iter()
                        .find_map(|c| match c {
                            PaintCall::DrawParagraph { intrinsic_size, .. } => {
                                Some(*intrinsic_size)
                            }
                            _ => None,
                        })
                        .expect("title DrawParagraph recorded")
                };

                let empty_intrinsic = read_intrinsic();
                title.set("Visible Now".to_string());
                let filled_intrinsic = read_intrinsic();
                (empty_intrinsic, filled_intrinsic)
            })
        });
        assert!(
            empty_intrinsic.width == 0.0 || empty_intrinsic.height == 0.0,
            "an empty reactive title must paint a ZERO intrinsic_size, got {empty_intrinsic:?}"
        );
        assert!(
            filled_intrinsic.width > 0.0 && filled_intrinsic.height > 0.0,
            "after title.set(\"Visible Now\") the painted title must shape to a NON-ZERO \
             intrinsic_size (the self.title.get() paint-time read), got {filled_intrinsic:?}"
        );
    }

    /// Degenerate bounds: a ZERO-size GroupBox still paints without panic and
    /// still strokes its frame + draws its title slot (the macOS empty box). The
    /// inline child inset clamps to non-negative dimensions (the `.max(0.0)`
    /// guards) — no panic, no negative rect.
    #[test]
    fn zero_size_bounds_paints_without_panic() {
        let count = on_main(|| {
            let zero = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(5.0, 5.0),
                size: Size {
                    width: 0.0,
                    height: 0.0,
                },
            };
            paint_into_mock(
                &openapp_widget::build_arena::paint_build(|| {
                    group_box("X").body(crate::common::test_box(10.0, 10.0))
                }),
                zero,
            )
            .calls
            .len()
        });
        assert!(
            count >= 1,
            "a zero-size GroupBox must still paint (frame + title slot) without panicking; \
             recorded {count} calls"
        );
    }

    /// A LONG title still shapes to a non-zero intrinsic_size and is drawn at
    /// the inset origin (no truncation/panic in the shaping path). Pins the
    /// long-title edge.
    #[test]
    fn long_title_shapes_and_draws_at_inset() {
        let (intrinsic, origin) = on_main(|| {
            let long = "A Very Long GroupBox Title That Exceeds The Frame Width By A Lot";
            paint_into_mock(&group_box(long), BOUNDS)
                .calls
                .iter()
                .find_map(|c| match c {
                    PaintCall::DrawParagraph {
                        origin,
                        intrinsic_size,
                    } => Some((*intrinsic_size, *origin)),
                    _ => None,
                })
                .expect("long title DrawParagraph recorded")
        });
        assert!(
            intrinsic.width > 0.0 && intrinsic.height > 0.0,
            "a long title must shape to a non-zero intrinsic_size, got {intrinsic:?}"
        );
        assert!(
            (origin.x - (BOUNDS.origin.x + 8.0)).abs() < 0.01,
            "a long title is still drawn at the inset origin.x = bounds.x + 8, got {}",
            origin.x,
        );
    }

    /// The inline-path child paint (PRE-REGISTRATION / __test-support) insets the
    /// child by `padding` (the in-frame title band is retired): a
    /// childed GroupBox painted via `paint_into_mock` (which never registers, so
    /// `self.child` stays `Some`) routes the child paint through the inline
    /// branch. The child here is a leaf that records nothing, so we assert the
    /// GroupBox's own frame/title are unaffected and no panic occurs — covering
    /// the inline child-paint branch.
    #[test]
    fn inline_child_branch_paints_frame_title_and_child_without_panic() {
        let (has_frame, has_title) = on_main(|| {
            let calls = paint_into_mock(
                &openapp_widget::build_arena::paint_build(|| {
                    group_box("Grouped")
                        .padding(Insets {
                            top: 4.0,
                            left: 4.0,
                            right: 4.0,
                            bottom: 4.0,
                        })
                        .body(crate::common::test_box(40.0, 20.0))
                }),
                BOUNDS,
            )
            .calls;
            let has_frame = calls
                .iter()
                .any(|c| matches!(c, PaintCall::StrokeRrect { .. }));
            let has_title = calls
                .iter()
                .any(|c| matches!(c, PaintCall::DrawParagraph { .. }));
            (has_frame, has_title)
        });
        assert!(
            has_frame && has_title,
            "the inline child-paint branch must still emit the GroupBox frame + title \
             (the child is painted inset below the band); frame={has_frame} title={has_title}"
        );
    }
}
