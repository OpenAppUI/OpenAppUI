//! The shaped state of a laid-out paragraph, and its release.
//!
//! A shaped paragraph keeps roughly 250 bytes per character alive: Skia's
//! cluster table, runs and lines, the per-glyph ink, and any recorded
//! drawing. A document holds one for every block, on screen or not, so that
//! state would grow with the document's length.
//!
//! A paragraph that carries a *reshape recipe* (see
//! [`LaidOutParagraph::with_reshape`](super::LaidOutParagraph)) may give that
//! state back. The paragraph object stays: its text, its source map and
//! every number it has already answered are kept. The next query that needs
//! the shape runs the recipe, which repeats the original shaping call with
//! the original inputs.
//!
//! Which paragraphs stay shaped is one thread-wide budget
//! ([`set_shaped_paragraph_budget`]). When the releasable paragraphs
//! together pass it, the least recently used ones are released. A paragraph
//! without a recipe is never released and never counted.

use core::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use super::LaidOutParagraph;

/// One inked glyph: its cluster's byte range, its line, its placed outline.
pub(super) type GlyphInk = (core::ops::Range<usize>, usize, skia_safe::Rect);

/// Runs the original shaping call again.
pub(crate) type Reshape = Rc<dyn Fn() -> LaidOutParagraph>;

/// Default thread-wide budget for releasable shaped paragraphs.
const DEFAULT_BUDGET: usize = 8 * 1024 * 1024;
/// A sweep releases down to this share of the budget, so the paragraphs
/// shaped right after it do not each start another sweep.
const SWEEP_TO_PERCENT: usize = 75;
/// Estimated bytes a shaped paragraph keeps, beyond its text: a fixed part
/// (the paragraph object, a run with its inline arrays, a line) and a part
/// per text byte (clusters, glyphs, positions, ink, blobs, index maps).
const FIXED_COST: usize = 4096;
const COST_PER_TEXT_BYTE: usize = 256;

/// The native paragraph and what was captured from it at shaping time.
pub(crate) struct Shape {
    paragraph: skia_safe::textlayout::Paragraph,
    pub(super) glyph_ink: Vec<GlyphInk>,
    /// Where each line's glyphs are painted.
    pub(super) painted_baselines: Vec<f32>,
    /// Each line's row `(top, advance)`.
    pub(super) line_boxes: Vec<(f32, f32)>,
}

impl core::ops::Deref for Shape {
    type Target = skia_safe::textlayout::Paragraph;
    fn deref(&self) -> &Self::Target {
        &self.paragraph
    }
}

#[derive(Default)]
struct State {
    shape: RefCell<Option<Rc<Shape>>>,
    recorded: RefCell<Option<openapp_paint::RecordedParagraph>>,
    line_recordings: RefCell<Vec<Option<openapp_paint::RecordedParagraph>>>,
}

struct Releasable {
    state: State,
    reshape: Reshape,
    cost: usize,
    /// Tick of the last use; the sweep releases the smallest first.
    used: Cell<u64>,
    /// Whether `cost` is currently part of the thread's total.
    counted: Cell<bool>,
}

impl Drop for Releasable {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        if self.counted.get() {
            // Unavailable only while the thread is ending, when the
            // registry is going away with it.
            let _ = REGISTRY.try_with(|registry| {
                let mut registry = registry.borrow_mut();
                registry.bytes = registry.bytes.saturating_sub(self.cost);
            });
        }
    }
}

enum Holder {
    Fixed(State),
    Releasable(Rc<Releasable>),
}

/// A paragraph's shaped state: absent (an empty paragraph), fixed, or
/// releasable.
pub(crate) struct ShapeSlot(Holder);

impl Default for ShapeSlot {
    fn default() -> Self {
        Self(Holder::Fixed(State::default()))
    }
}

impl ShapeSlot {
    pub(super) fn new(
        paragraph: skia_safe::textlayout::Paragraph,
        glyph_ink: Vec<GlyphInk>,
        painted_baselines: Vec<f32>,
        line_boxes: Vec<(f32, f32)>,
    ) -> Self {
        Self(Holder::Fixed(State {
            shape: RefCell::new(Some(Rc::new(Shape {
                paragraph,
                glyph_ink,
                painted_baselines,
                line_boxes,
            }))),
            ..State::default()
        }))
    }

    fn state(&self) -> &State {
        match &self.0 {
            Holder::Fixed(state) => state,
            Holder::Releasable(shared) => &shared.state,
        }
    }

    /// The shape, shaping again first if it was released. `None` only for a
    /// paragraph that never had one.
    #[cfg_attr(debug_assertions, inline(never))]
    pub(super) fn get(&self) -> Option<Rc<Shape>> {
        match &self.0 {
            Holder::Fixed(state) => state.shape.borrow().clone(),
            Holder::Releasable(shared) => {
                shared.used.set(next_tick());
                if let Some(shape) = shared.state.shape.borrow().as_ref() {
                    return Some(shape.clone());
                }
                let fresh = (shared.reshape)().shape.into_shape();
                RESHAPES.with(|count| count.set(count.get() + 1));
                shared.state.shape.replace(fresh.clone());
                if fresh.is_some() {
                    count(shared);
                }
                fresh
            }
        }
    }

    /// The native paragraph for the one query that walks it mutably.
    pub(super) fn get_mut(&mut self) -> Option<&mut skia_safe::textlayout::Paragraph> {
        // Shapes again if released; the handle it returns is dropped at
        // once, leaving the slot the only owner.
        drop(self.get());
        let state = match &mut self.0 {
            Holder::Fixed(state) => state,
            // A shared slot is reached mutably only before it is published.
            Holder::Releasable(shared) => &mut Rc::get_mut(shared)?.state,
        };
        let shape = Rc::get_mut(state.shape.get_mut().as_mut()?)?;
        Some(&mut shape.paragraph)
    }

    fn into_shape(self) -> Option<Rc<Shape>> {
        match self.0 {
            Holder::Fixed(state) => state.shape.into_inner(),
            Holder::Releasable(shared) => shared.state.shape.borrow().clone(),
        }
    }

    /// The paragraph's recorded drawing, made once per shaping lifetime.
    pub(super) fn recorded(
        &self,
        record: impl FnOnce() -> openapp_paint::RecordedParagraph,
    ) -> openapp_paint::RecordedParagraph {
        if let Some(recorded) = self.state().recorded.borrow().as_ref() {
            return recorded.clone();
        }
        let recorded = record();
        self.state().recorded.replace(Some(recorded.clone()));
        recorded
    }

    pub(super) fn has_recording(&self) -> bool {
        self.state().recorded.borrow().is_some()
            || !self.state().line_recordings.borrow().is_empty()
    }

    pub(super) fn clear_recordings(&self) {
        self.state().recorded.replace(None);
        self.state().line_recordings.borrow_mut().clear();
    }

    pub(super) fn line_recordings(
        &self,
    ) -> &RefCell<Vec<Option<openapp_paint::RecordedParagraph>>> {
        &self.state().line_recordings
    }

    /// Make the shape releasable: `reshape` repeats the shaping call that
    /// produced it. No effect on a paragraph without a shape.
    #[cfg_attr(debug_assertions, inline(never))]
    pub(super) fn make_releasable(&mut self, reshape: Reshape, text_len: usize) {
        let state = match &mut self.0 {
            Holder::Fixed(state) => core::mem::take(state),
            Holder::Releasable(_) => return,
        };
        if state.shape.borrow().is_none() {
            self.0 = Holder::Fixed(state);
            return;
        }
        let shared = Rc::new(Releasable {
            state,
            reshape,
            cost: FIXED_COST + COST_PER_TEXT_BYTE * text_len,
            used: Cell::new(next_tick()),
            counted: Cell::new(false),
        });
        REGISTRY.with(|registry| registry.borrow_mut().slots.push(Rc::downgrade(&shared)));
        count(&shared);
        self.0 = Holder::Releasable(shared);
    }

    #[cfg(test)]
    pub(super) fn into_native(self) -> Option<skia_safe::textlayout::Paragraph> {
        Rc::try_unwrap(self.into_shape()?)
            .ok()
            .map(|shape| shape.paragraph)
    }

    /// Whether the shape is currently held (false after a release).
    #[cfg(test)]
    pub(super) fn is_shaped(&self) -> bool {
        self.state().shape.borrow().is_some()
    }
}

struct Registry {
    slots: Vec<Weak<Releasable>>,
    /// Estimated bytes of every counted slot.
    bytes: usize,
    budget: usize,
    /// `slots.len()` right after the last pruning of dropped entries.
    pruned_len: usize,
}

thread_local! {
    static REGISTRY: RefCell<Registry> = const {
        RefCell::new(Registry {
            slots: Vec::new(),
            bytes: 0,
            budget: DEFAULT_BUDGET,
            pruned_len: 0,
        })
    };
    static TICK: Cell<u64> = const { Cell::new(0) };
    static RESHAPES: Cell<u64> = const { Cell::new(0) };
    static RELEASES: Cell<u64> = const { Cell::new(0) };
}

#[cfg_attr(debug_assertions, inline(never))]
fn next_tick() -> u64 {
    TICK.with(|tick| {
        let next = tick.get() + 1;
        tick.set(next);
        next
    })
}

/// Add a shaped slot to the total, then release others if over budget.
#[cfg_attr(debug_assertions, inline(never))]
fn count(slot: &Rc<Releasable>) {
    let victims = REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        if !slot.counted.replace(true) {
            registry.bytes += slot.cost;
        }
        if registry.slots.len() > 64 && registry.slots.len() > registry.pruned_len * 2 {
            registry.slots.retain(|weak| weak.strong_count() > 0);
            registry.pruned_len = registry.slots.len();
        }
        if registry.bytes <= registry.budget {
            return Vec::new();
        }
        let target = registry.budget / 100 * SWEEP_TO_PERCENT;
        let mut shaped: Vec<Rc<Releasable>> = registry
            .slots
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|other| other.counted.get() && !Rc::ptr_eq(other, slot))
            .collect();
        shaped.sort_by_key(|other| other.used.get());
        let mut remaining = registry.bytes;
        let mut victims = Vec::new();
        for other in shaped {
            if remaining <= target {
                break;
            }
            remaining -= other.cost;
            victims.push(other);
        }
        victims
    });
    // Released outside the registry borrow: dropping native state may free
    // other paragraphs, whose drop takes that borrow.
    for victim in victims {
        release(&victim);
    }
}

#[cfg_attr(debug_assertions, inline(never))]
fn release(slot: &Releasable) {
    // A slot whose state is being read right now is skipped; it stays
    // counted and is a candidate again in the next sweep.
    let (Ok(mut shape), Ok(mut recorded), Ok(mut lines)) = (
        slot.state.shape.try_borrow_mut(),
        slot.state.recorded.try_borrow_mut(),
        slot.state.line_recordings.try_borrow_mut(),
    ) else {
        return;
    };
    let (shape, recorded, lines) = (shape.take(), recorded.take(), core::mem::take(&mut *lines));
    if slot.counted.replace(false) {
        REGISTRY.with(|registry| {
            let mut registry = registry.borrow_mut();
            registry.bytes = registry.bytes.saturating_sub(slot.cost);
        });
    }
    RELEASES.with(|count| count.set(count.get() + 1));
    drop((shape, recorded, lines));
}

/// What the current thread's releasable shaped paragraphs amount to, as
/// reported by [`shaped_paragraph_usage`]: how many estimated bytes of shaped
/// state document paragraphs hold right now, the budget they are held under
/// ([`set_shaped_paragraph_budget`]), and how often a shape was released and
/// built again. A high reshape count next to a small budget means the budget
/// is smaller than what the application reads at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ShapedParagraphUsage {
    /// Estimated bytes of the paragraphs currently shaped.
    pub bytes: usize,
    /// The budget those bytes are held under.
    pub budget: usize,
    /// How often a released paragraph was shaped again, since thread start.
    pub reshapes: u64,
    /// How often a paragraph's shape was released, since thread start.
    pub releases: u64,
}

/// The current thread's releasable shaped paragraphs: their estimated size,
/// the budget, and how often shapes were released and rebuilt.
#[cfg_attr(debug_assertions, inline(never))]
pub fn shaped_paragraph_usage() -> ShapedParagraphUsage {
    let (bytes, budget) = REGISTRY.with(|registry| {
        let registry = registry.borrow();
        (registry.bytes, registry.budget)
    });
    ShapedParagraphUsage {
        bytes,
        budget,
        reshapes: RESHAPES.with(Cell::get),
        releases: RELEASES.with(Cell::get),
    }
}

/// Set how many estimated bytes of releasable shaped paragraphs the current
/// thread keeps, returning the previous budget. Document paragraphs outside
/// the budget give their shaped state back and shape again when next read;
/// the most recently used one always stays. Takes effect at the next
/// shaping.
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_shaped_paragraph_budget(bytes: usize) -> usize {
    REGISTRY.with(|registry| core::mem::replace(&mut registry.borrow_mut().budget, bytes))
}
