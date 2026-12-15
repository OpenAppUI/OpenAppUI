//! **Rows minted in the post-walk commit are laid out BEFORE
//! paint.** A fixture host sizes its row count from its COMMITTED height (a
//! windowed list), so it can only learn it after the walk: its
//! `commit_layout_side_effect` enqueues the mint through
//! [`request_row_commit`]. The legs pin, through `Runtime::tick`:
//! - the rows have committed bounds and paint in the SAME tick that minted
//!   them (first frame, and a resize);
//! - the step lays each host out once and refuses a request made while it
//!   runs (`widget::row_commit_refused`, the refusal counter);
//! - the step solves ONLY the host's subtree: one extra shadow solve whose
//!   reconcile walked the host and its rows, never the window root;
//! - the next tick is idle and keeps the rows; the window's next real solve
//!   adopts them with the step's geometry;
//! - the named exception, a row that is itself a scroll root: its extent
//!   lands in the minting tick through the settle round (at most one extra
//!   window walk); without that round the host owes exactly the next frame.
//!
//! Run: `cargo nextest run -p openapp-widget --lib -E 'test(row_commit_tests::)'`

use super::row_commit::{request_row_commit, take_row_commit_counts};
use super::{tests_support::on_main, CommittedRect, Runtime};
use crate::{PaintCtx, Renderable, Widget};
use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use std::{
    cell::{Cell, RefCell},
    num::NonZeroU64,
    rc::Rc,
};

const ROW_H: f32 = 20.0;

/// One row: a fixed-height leaf that counts its paints. A `greedy` row asks
/// its host for another row commit from its own commit hook and records the
/// answer — the request the step must refuse.
struct RowLeaf {
    painted: Rc<Cell<u32>>,
    greedy: Option<(WidgetId, Rc<Cell<Option<bool>>>)>,
}
impl Renderable for RowLeaf {
    fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {
        self.painted.set(self.painted.get() + 1);
    }
}
impl Widget for RowLeaf {
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::new(Size {
            width: 0.0,
            height: ROW_H,
        }))
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn layout_style(&self) -> crate::LayoutStyle {
        crate::LayoutStyle {
            height: Some(Dimension::Px(ROW_H)),
            ..Default::default()
        }
    }
    fn commit_layout_side_effect(&self, _: CommittedRect) {
        if let Some((host, answer)) = &self.greedy {
            if answer.get().is_none() {
                answer.set(Some(request_row_commit(*host, |_| {})));
            }
        }
    }
}

/// A row that is itself a scroll root: a `children` viewport whose 100 px
/// content is laid out as a separate root (its extent is the controller's
/// `content_size`).
struct ScrollRow {
    controller: crate::ScrollController,
    pending: Option<Box<dyn Widget>>,
    content: Option<WidgetId>,
}
impl Renderable for ScrollRow {
    fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
}
impl Widget for ScrollRow {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut crate::WidgetArena) {
        if let Some(content) = self.pending.take() {
            self.content = Some(arena.insert_dyn(content).0);
        }
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.content);
    }
    fn layout_style(&self) -> crate::LayoutStyle {
        crate::LayoutStyle {
            height: Some(Dimension::Px(ROW_H)),
            ..Default::default()
        }
    }
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::ScrollViewport {
            content_id: self.content,
            horizontal: false,
        })
    }
    fn mount(&self, mount: &crate::MountCtx<'_>) {
        mount.scroll_viewport(
            crate::ScrollViewport::new(
                &self.controller,
                crate::ScrollAxes::Vertical,
                crate::EdgePolicy::Chain,
            )
            .children(),
        );
    }
}
/// The scroll row's content: 100 px tall, five rows' worth.
struct Content;
impl Renderable for Content {
    fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
}
impl Widget for Content {
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::new(Size {
            width: 0.0,
            height: 5.0 * ROW_H,
        }))
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn layout_style(&self) -> crate::LayoutStyle {
        crate::LayoutStyle {
            height: Some(Dimension::Px(5.0 * ROW_H)),
            ..Default::default()
        }
    }
}

/// What a test reads back from the mounted fixture.
#[derive(Clone, Default)]
struct Rows {
    host: Rc<Cell<Option<WidgetId>>>,
    rows: Rc<RefCell<Vec<(SignalScope, WidgetId)>>>,
    painted: Rc<RefCell<Vec<Rc<Cell<u32>>>>>,
    greedy: bool,
    greedy_answer: Rc<Cell<Option<bool>>>,
    /// Mint `ScrollRow`s instead of leaves; their controllers, in row order.
    scroll_rows: bool,
    controllers: Rc<RefCell<Vec<crate::ScrollController>>>,
}
impl Rows {
    fn ids(&self) -> Vec<WidgetId> {
        self.rows.borrow().iter().map(|(_, id)| *id).collect()
    }
    fn paints(&self) -> Vec<u32> {
        self.painted.borrow().iter().map(|p| p.get()).collect()
    }
}

/// The host: a full-height column whose row count is its committed height
/// over `ROW_H`. Learns it only in the post-walk commit hook.
struct Host(Rows);
impl Renderable for Host {
    fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
}
impl Widget for Host {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.0.rows.borrow().iter().map(|(_, id)| *id));
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.0.rows.borrow_mut().retain(|(_, row)| *row != id);
    }
    fn layout_style(&self) -> crate::LayoutStyle {
        crate::LayoutStyle {
            height: Some(Dimension::Percent(1.0)),
            ..Default::default()
        }
    }
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::FlexContainer {
            axis: crate::FlexDirection::Column,
            gap: 0.0,
            padding: openapp_geo::Insets::ZERO,
            align: crate::AlignItems::Stretch,
            justify: crate::JustifyContent::Start,
        })
    }
    fn commit_layout_side_effect(&self, rect: CommittedRect) {
        let want = (rect.size.height / ROW_H).floor() as usize;
        if want == self.0.rows.borrow().len() {
            return;
        }
        let fixture = self.0.clone();
        let host = fixture.host.get().expect("host id stamped at mount");
        request_row_commit(host, move |commit| {
            while fixture.rows.borrow().len() < want {
                let painted = Rc::new(Cell::new(0));
                let greedy = (fixture.greedy && fixture.rows.borrow().is_empty())
                    .then(|| (commit.host(), Rc::clone(&fixture.greedy_answer)));
                let leaf = RowLeaf {
                    painted: Rc::clone(&painted),
                    greedy,
                };
                let controllers = (fixture.scroll_rows).then(|| Rc::clone(&fixture.controllers));
                let Some(row) = commit.mint(move || match controllers {
                    Some(controllers) => {
                        let controller = crate::ScrollController::new();
                        controllers.borrow_mut().push(controller.clone());
                        Box::new(ScrollRow {
                            controller,
                            pending: Some(Box::new(Content)),
                            content: None,
                        })
                    }
                    None => Box::new(leaf),
                }) else {
                    break;
                };
                fixture.rows.borrow_mut().push(row);
                fixture.painted.borrow_mut().push(painted);
            }
            while fixture.rows.borrow().len() > want {
                let (scope, id) = fixture.rows.borrow_mut().pop().expect("non-empty");
                fixture.painted.borrow_mut().pop();
                assert!(commit.drop_row(id), "the host's own row drops");
                drop(scope);
            }
        });
    }
}

/// The window root: a stretch column holding the host.
struct Root(WidgetId);
impl Renderable for Root {
    fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.push(self.0);
    }
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::FlexContainer {
            axis: crate::FlexDirection::Column,
            gap: 0.0,
            padding: openapp_geo::Insets::ZERO,
            align: crate::AlignItems::Stretch,
            justify: crate::JustifyContent::Start,
        })
    }
}

fn mount(window: u64, greedy: bool) -> (Runtime, Rows, WidgetId) {
    mount_rows(
        window,
        Rows {
            greedy,
            ..Rows::default()
        },
    )
}

fn mount_rows(window: u64, rows: Rows) -> (Runtime, Rows, WidgetId) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(window).unwrap()));
    let (host, _) = rt.insert_dyn_scoped(Box::new(Host(rows.clone())));
    rows.host.set(Some(host));
    let (root, _) = rt.insert_dyn_scoped(Box::new(Root(host)));
    rt.set_root(root);
    (rt, rows, root)
}

fn tick(rt: &mut Runtime, size: Size) {
    rt.tick(&[], size, &mut MockPainter::new());
}

/// Every row has a committed rect, stacked top-down from the host's origin.
fn assert_laid_out(rt: &Runtime, rows: &Rows, when: &str) {
    let host = rt
        .bounds
        .get(rows.host.get().unwrap())
        .expect("host committed");
    for (i, id) in rows.ids().into_iter().enumerate() {
        let rect = rt.bounds.get(id).unwrap_or_else(|| {
            panic!(
            "[w6-05b2a] {when}: row {i} minted in the commit has NO committed bounds before paint \
             (it would be laid out one frame late, by the next solve)")
        });
        assert_eq!(
            (rect.origin.x, rect.origin.y, rect.size.height),
            (host.origin.x, host.origin.y + i as f32 * ROW_H, ROW_H),
            "[w6-05b2a] {when}: row {i} is not stacked in its host {host:?}: {rect:?}"
        );
    }
}

const VIEW: Size = Size {
    width: 200.0,
    height: 100.0,
};

#[test]
fn rows_minted_in_the_commit_paint_in_the_same_tick() {
    on_main(|| {
        let (mut rt, rows, _) = mount(605_201, false);
        tick(&mut rt, VIEW);
        assert_eq!(
            rows.ids().len(),
            5,
            "the host minted 100 / 20 rows in its first commit"
        );
        assert_laid_out(&rt, &rows, "first tick");
        assert!(
            rows.paints().iter().all(|p| *p == 1),
            "[w6-05b2a] every row minted in the first tick paints in that tick: {:?}",
            rows.paints()
        );
    })
}

#[test]
fn a_resize_mints_and_lays_out_its_rows_in_the_resize_tick() {
    on_main(|| {
        let (mut rt, rows, _) = mount(605_202, false);
        tick(&mut rt, VIEW);
        tick(&mut rt, VIEW);
        let before = rows.paints().len();
        tick(
            &mut rt,
            Size {
                width: 200.0,
                height: 160.0,
            },
        );
        assert_eq!(rows.ids().len(), 8, "the resized host minted 160 / 20 rows");
        assert_laid_out(&rt, &rows, "resize tick (grow)");
        assert!(
            rows.paints()[before..].iter().all(|p| *p == 1),
            "[w6-05b2a] the rows a resize minted paint in the resize tick: {:?}",
            rows.paints()
        );
        tick(
            &mut rt,
            Size {
                width: 200.0,
                height: 60.0,
            },
        );
        assert_eq!(
            rows.ids().len(),
            3,
            "the shrunk host dropped down to 60 / 20 rows"
        );
        assert_laid_out(&rt, &rows, "resize tick (shrink)");
    })
}

#[test]
fn the_step_lays_out_each_host_once_and_refuses_a_request_made_during_it() {
    on_main(|| {
        let (mut rt, rows, _) = mount(605_203, true);
        let _ = take_row_commit_counts();
        tick(&mut rt, VIEW);
        assert_eq!(rows.greedy_answer.get(), Some(false),
        "[w6-05b2a] a row asking its host for another commit while the step lays it out is REFUSED");
        assert_eq!(take_row_commit_counts(), (1, 1),
        "[w6-05b2a] (refused, host re-solves) in the minting tick: one refusal, the host laid out once");
        assert_laid_out(&rt, &rows, "minting tick with a refused re-request");
        tick(&mut rt, VIEW);
        assert_eq!(
            take_row_commit_counts(),
            (0, 0),
            "an idle tick requests and solves nothing"
        );
    })
}

#[test]
fn the_step_solves_only_the_host_subtree() {
    on_main(|| {
        let (mut rt, rows, root) = mount(605_204, false);
        tick(&mut rt, VIEW);
        tick(&mut rt, VIEW);
        let _ = crate::shadow::take_layout_work_counts();
        crate::shadow::arm_reconcile_walk_log(true);
        tick(
            &mut rt,
            Size {
                width: 200.0,
                height: 160.0,
            },
        );
        let walks = crate::shadow::take_reconcile_walk_log();
        crate::shadow::arm_reconcile_walk_log(false);
        let (solves, _) = crate::shadow::take_layout_work_counts();
        let host = rows.host.get().unwrap();
        assert_eq!(walks.len(), 2,
        "[w6-05b2a] the resize tick reconciles twice: the window solve, then the host-local step \
         (not a second window walk, not a next-frame solve): {walks:?}");
        assert_eq!(
            solves, 2,
            "[w6-05b2a] one window solve + one host-local solve"
        );
        assert!(
            walks[0].0.contains(&root),
            "the first reconcile is the window's"
        );
        let mut subtree: std::collections::HashSet<WidgetId> = rows.ids().into_iter().collect();
        subtree.insert(host);
        let walked: std::collections::HashSet<WidgetId> = walks[1].0.iter().copied().collect();
        assert_eq!(
            (walked.len(), walked),
            (walks[1].0.len(), subtree),
            "[w6-05b2a] the step's reconcile walks exactly the host and its rows, never the root"
        );
    })
}

#[test]
fn the_next_window_solve_agrees_with_the_step() {
    on_main(|| {
        let (mut rt, rows, root) = mount(605_205, false);
        tick(&mut rt, VIEW);
        assert_laid_out(&rt, &rows, "minting tick");
        let stepped: Vec<_> = rows.ids().into_iter().map(|id| rt.bounds.get(id)).collect();
        let _ = crate::shadow::take_layout_work_counts();
        tick(&mut rt, VIEW);
        assert_eq!(
            crate::shadow::take_layout_work_counts(),
            (0, 0),
            "[w6-05b2a] the tick after a row commit is idle: the step left no layout debt"
        );
        let idle: Vec<_> = rows.ids().into_iter().map(|id| rt.bounds.get(id)).collect();
        assert_eq!(
            idle, stepped,
            "[w6-05b2a] an idle (skipped) pass re-publishes the step's rows"
        );
        // Force a real window solve that adopts the rows into the persistent tree.
        rt.arena
            .borrow()
            .with_dirty_bits(root, |bits| bits.mark_layout());
        tick(&mut rt, VIEW);
        let solved: Vec<_> = rows.ids().into_iter().map(|id| rt.bounds.get(id)).collect();
        assert_eq!(
            solved, stepped,
            "[w6-05b2a] the window's own solve of the rows matches the host-local step's geometry"
        );
    })
}

/// The named exception: a row
/// that is itself a scroll root. The step does not solve its nested content
/// root, so it cannot commit that extent. Measured: the viewport's mount
/// leaves signal work, so the bounded settle round runs one more window
/// solve IN THE MINTING TICK, which solves the content roots and commits the
/// extent there — at most one extra window walk, not a frame
/// late. Nothing is owed afterwards.
#[test]
fn a_scroll_root_row_gets_its_extent_from_the_settle_round_in_the_minting_tick() {
    on_main(|| {
        let (mut rt, rows, root) = mount_rows(
            605_206,
            Rows {
                scroll_rows: true,
                ..Rows::default()
            },
        );
        crate::shadow::arm_reconcile_walk_log(true);
        tick(&mut rt, VIEW);
        let walks = crate::shadow::take_reconcile_walk_log();
        crate::shadow::arm_reconcile_walk_log(false);
        assert_eq!(rows.ids().len(), 5);
        assert_laid_out(&rt, &rows, "minting tick (scroll-root rows)");
        assert_eq!(
            rows.controllers.borrow()[0]
                .content_size_signal()
                .peek()
                .height,
            5.0 * ROW_H,
            "[w6-05b2a] a scroll-root row's extent is committed by the end of its minting tick"
        );
        let window_walks = walks
            .iter()
            .filter(|(walked, _)| walked.contains(&root))
            .count();
        assert!(window_walks <= 2,
        "[w6-05b2a] scroll-root rows cost at most w7-03's ONE extra window walk: {window_walks}");
        assert!(
            !rt.needs_redraw(),
            "[w6-05b2a] nothing is owed after the minting tick"
        );
        let _ = crate::shadow::take_layout_work_counts();
        tick(&mut rt, VIEW);
        assert_eq!(
            crate::shadow::take_layout_work_counts(),
            (0, 0),
            "then idle"
        );
    })
}

/// The step's own bound for the same exception, with no settle round (a bare
/// layout + paint): the host owes EXACTLY the next frame. Paint's end
/// re-marks it, so `needs_redraw` asks for that frame, whose real solve
/// commits the extent; the frame after it is idle.
#[test]
fn without_a_settle_round_a_scroll_root_row_owes_exactly_the_next_frame() {
    on_main(|| {
        let (mut rt, rows, _) = mount_rows(
            605_207,
            Rows {
                scroll_rows: true,
                ..Rows::default()
            },
        );
        rt.layout(VIEW);
        rt.paint(&mut MockPainter::new());
        assert_laid_out(&rt, &rows, "bare layout + paint (scroll-root rows)");
        assert_eq!(
            rows.controllers.borrow()[0].content_size_signal().peek(),
            Size::default(),
            "[w6-05b2a] the step does not solve a row's nested content root: no extent yet"
        );
        assert!(
            rt.needs_redraw(),
            "[w6-05b2a] the host owes the next frame (paint's end re-marked it)"
        );
        tick(&mut rt, VIEW);
        assert_eq!(
            rows.controllers.borrow()[0]
                .content_size_signal()
                .peek()
                .height,
            5.0 * ROW_H,
            "[w6-05b2a] the owed frame's real solve commits the nested extent"
        );
        assert!(!rt.needs_redraw(), "[w6-05b2a] the debt is that one frame");
        let _ = crate::shadow::take_layout_work_counts();
        tick(&mut rt, VIEW);
        assert_eq!(
            crate::shadow::take_layout_work_counts(),
            (0, 0),
            "then idle"
        );
    })
}

// ── w6-05b2-i — the mounted rows' ink reaches their content at PREPARE ──

/// A row's content that records, at each geometry preparation, the text ink
/// its cascade hands it (what a label bakes into its paragraph).
struct InkProbe {
    row: usize,
    bounds: crate::GeometryBounds,
    seen: Rc<RefCell<Vec<(usize, openapp_paint::Color)>>>,
}
impl Renderable for InkProbe {
    fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
}
impl Widget for InkProbe {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<crate::GeometryMount> {
        Some(crate::GeometryMount::bounds(&self.bounds))
    }
    fn prepare_geometry(&self, ctx: &crate::GeometryCtx<'_>, _: CommittedRect) {
        self.seen
            .borrow_mut()
            .push((self.row, ctx.theme.ink(ctx.app_theme)));
    }
}

/// A host of three mounted rows through `ItemRows`; row `selected` is selected.
struct InkHost {
    rows: crate::ItemRows<usize>,
    selected: openapp_signals::Signal<usize>,
    seen: Rc<RefCell<Vec<(usize, openapp_paint::Color)>>>,
}
impl Renderable for InkHost {
    fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
}
impl Widget for InkHost {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.rows.children(out);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.rows.forget(id);
    }
    fn mount(&self, mount: &crate::MountCtx<'_>) {
        self.rows.bind(mount);
    }
    fn layout_style(&self) -> crate::LayoutStyle {
        crate::LayoutStyle {
            height: Some(Dimension::Percent(1.0)),
            ..Default::default()
        }
    }
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::StructuralContainer {
            own_size: crate::OwnSize::Auto,
            children: Vec::new(),
        })
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[crate::SolvedChild],
    ) -> Option<crate::StructuralPlacement> {
        let selected = self.selected.clone();
        let state: crate::RowState<usize> = Rc::new(move |row: &usize| crate::ItemState {
            selected: *row == selected.get(),
            ..Default::default()
        });
        let seen = Rc::clone(&self.seen);
        let template: crate::RowTemplate<usize> = Rc::new(move |row: &usize, _| {
            Box::new(InkProbe {
                row: *row,
                bounds: crate::GeometryBounds::default(),
                seen: Rc::clone(&seen),
            }) as Box<dyn Widget>
        });
        self.rows.want(vec![0, 1, 2], Some(0), &state, &template);
        Some(crate::StructuralPlacement {
            own_size: None,
            children: self.rows.placements(|row| {
                Some(openapp_geo::space::Rect::new(
                    0.0,
                    *row as f32 * ROW_H,
                    own.width,
                    ROW_H,
                ))
            }),
        })
    }
}

// Two distinct palette inks (the P3.7.1 palette rule covers `src/`).
const INK_A: openapp_paint::Color = openapp_style::palette::HIGH_CONTRAST_PRIMARY_DARK;
const INK_B: openapp_paint::Color = openapp_style::palette::SYSTEM_BLUE_PRIMARY_LIGHT;

/// The last ink each row's content prepared with.
fn last_inks(
    seen: &RefCell<Vec<(usize, openapp_paint::Color)>>,
) -> [Option<openapp_paint::Color>; 3] {
    let mut last = [None; 3];
    for (row, ink) in seen.borrow().iter() {
        last[*row] = Some(*ink);
    }
    last
}

/// The gate the coordinator named for ruling (a): a selected row's content
/// prepares (bakes) the host's selected ink, re-prepares when the host's ink
/// set changes, and a selection move re-inks both rows — the geometry walk
/// SUBSCRIBES the row's inherited `color` declaration.
#[test]
fn a_mounted_rows_content_prepares_with_its_rows_ink_and_reprepares_on_change() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(605_220).unwrap()));
        let seen: Rc<RefCell<Vec<(usize, openapp_paint::Color)>>> = Rc::default();
        let (rows, selected) =
            rt.scope_run(|| (crate::ItemRows::new(), openapp_signals::Signal::new(1usize)));
        rows.set_inks(crate::ItemInks {
            selected: Some(INK_A),
            ..Default::default()
        });
        let (host, _) = rt.insert_dyn_scoped(Box::new(InkHost {
            rows: rows.clone(),
            selected: selected.clone(),
            seen: Rc::clone(&seen),
        }));
        let (root, _) = rt.insert_dyn_scoped(Box::new(Root(host)));
        rt.set_root(root);
        tick(&mut rt, VIEW);
        tick(&mut rt, VIEW);
        let first = last_inks(&seen);
        assert_eq!(
            first[1],
            Some(INK_A),
            "[w6-05b2-i] the selected row's content prepared with {:?}, not the selected ink",
            first[1]
        );
        assert!(
            first[0].is_some() && first[0] != Some(INK_A),
            "[w6-05b2-i] an unselected row's content inherits its host's ink: {:?}",
            first[0]
        );
        rows.set_inks(crate::ItemInks {
            selected: Some(INK_B),
            ..Default::default()
        });
        tick(&mut rt, VIEW);
        assert_eq!(last_inks(&seen)[1], Some(INK_B),
        "[w6-05b2-i] the host's ink set changed but the selected row's content did not re-prepare with it");
        selected.set(2);
        tick(&mut rt, VIEW);
        let moved = last_inks(&seen);
        assert_eq!(
            (moved[1], moved[2]),
            (first[0], Some(INK_B)),
            "[w6-05b2-i] a selection move re-inks both rows' content at prepare"
        );
    })
}
