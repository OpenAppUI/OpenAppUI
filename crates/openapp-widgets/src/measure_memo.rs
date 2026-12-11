//! The measure-side shaping memo: `(content, style, width bucket) → Size`.
//!
//! # Why this exists (the gap)
//!
//! The connected-tree layout multiplies measure-callback invocation
//! counts (one `compute_layout_with_measure` per root drives
//! min-content / max-content / final passes across ALL text leaves), so
//! re-shaping every leaf from scratch on every pass is the
//! "Skia-shaping-inside-measure-probes" perf trap. This memo amortizes the
//! font-collection rebuild + shape by remembering the `Size` a
//! `(content, resolved-style, width-bucket)` triple shapes to.
//!
//! # Correctness contract (the `seam_p415_measure_memo.rs` gate)
//!
//! The memo is **correctness-transparent**: it must NEVER change the
//! `Size` the measure path returns vs a from-scratch shape. A hit returns
//! the stored `Size` bit-exactly (the `back_to_back` leg); a wrong
//! key / stale entry is forbidden by the per-axis oracle window. To make
//! that possible the key includes EVERY shaping input:
//!
//! - **content** — the exact string shaped;
//! - **resolved style** — [`openapp_text::ShapingKey`] exhaustively owns
//!   every text style and paragraph option input, including spacing,
//!   direction, content scale and tab stops;
//! - **width bucket** — **whole-px** (`oracle_sweep` forbids any coarser
//!   bucket: a bucket spanning a wrap boundary returns a height a full
//!   line off). `None` (unconstrained / max-content / single-line) is its
//!   own bucket, distinct from every finite width.
//! - **paragraph options** — the `max_lines` /
//!   `ellipsis` / finitize-SSOT `line_height` discriminant the MEASURE pass
//!   now honors (it threads `ParagraphOptions` through `shape_with` →
//!   `layout_with_paragraph_options`, exactly as the paint pass does). A cap /
//!   line-height change is therefore a MISS, so a clamped / re-spaced
//!   paragraph never serves the stale uncapped / default-spacing `Size`.
//!
//! # Width bucketing
//!
//! The wrap budget that drives shaping is a continuous `f32`, but the
//! shaped `Size` is a step function of width (it only changes at a wrap
//! boundary). Bucketing to whole-px collapses the sub-pixel continuum onto
//! the resolution at which the wrap decision is made (taffy rounds the
//! measure tree to whole px — `use_rounding` default), so two queries that
//! round to the same whole-px width are guaranteed to shape identically.
//! The bucket is `width.ceil()` (the conservative wrap budget at that
//! whole px); a finer bucket is unnecessary and a coarser one is forbidden.
//!
//! # Scope fences
//!
//! - **Baseline channel:** the key + the served value stay
//!   width/content/style only — no baseline input, no baseline output.
//!   Widening to a baseline channel would widen the measure's RETURN shape,
//!   not this memo's concern.
//! - **Deeper memo tuning:** this is the BASIC width→`Size` memo
//!   only. Cross-pass / shared shaping-cache tuning is out of scope, fenced
//!   by a perf test. Do not gold-plate.

use std::cell::Cell;
use std::rc::Rc;

use openapp_paint::cache::SoftCache;
use openapp_paint::Paragraph;
use openapp_text::{ParagraphOptions, ShapingKey, TextLayoutEngine, TextStyle as TextEngineStyle};

/// Whole-px width bucket. `None` (unconstrained / max-content /
/// single-line) is its own bucket value, distinct from every finite
/// width; a finite width buckets to `width.ceil()` whole px (the
/// conservative wrap budget at that whole px). A negative / non-finite
/// finite value collapses to the `0`-px finite bucket (never the `None`
/// bucket) — a degenerate constraint still shapes at width 0, not
/// single-line.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum WidthBucket {
    /// Unconstrained / max-content / single-line query (`None` width).
    Unbounded,
    /// A definite width, bucketed to whole px.
    Px(u32),
}

impl WidthBucket {
    fn of(width: Option<f32>) -> Self {
        match width {
            None => WidthBucket::Unbounded,
            Some(w) if w.is_finite() && w > 0.0 => WidthBucket::Px(w.ceil() as u32),
            // Infinite finite width is single-line — but it arrives as
            // `Some(f32::INFINITY)` from the closure default, so treat a
            // non-finite finite as Unbounded (single-line) and a
            // zero/negative as the 0-px bucket.
            Some(w) if !w.is_finite() => WidthBucket::Unbounded,
            Some(_) => WidthBucket::Px(0),
        }
    }
}

const MEASURE_CAPACITY: usize = 256;

/// Memo key — `(content, resolved-style, width-bucket, paragraph-options)`.
/// Every shaping input the engine consumes is present; nothing else is.
#[derive(Clone, PartialEq, Eq, Hash)]
struct MemoKey {
    content: String,
    shaping: ShapingKey,
    width: WidthBucket,
}

/// The measure-side shaping memo.
///
/// Interior-mutable (`RefCell`/`Cell`) so it lives behind the `&self`
/// widget discipline (the `cached_paragraph` precedent, `text.rs`). Shared
/// as an [`Rc`] so the SAME memo backs both the `Text::layout` single-leaf
/// measure path and the connected-tree shadow measure closure
/// (`measure_context`) — a hit on one is a hit on the other.
pub(crate) struct MeasureMemo {
    table: std::cell::RefCell<SoftCache<MemoKey, openapp_widget::Measured>>,
    hits: Cell<u64>,
    misses: Cell<u64>,
    /// The [`openapp_text::font_install_generation`] this memo
    /// last synchronised against. An app-wide font install (which changes which
    /// face a family name resolves to) bumps that generation; because the memo
    /// key cannot carry a collection identity (the collection is owned by
    /// `openapp-text`, not here), a stored `Size` shaped under the previous face
    /// would otherwise be served after the install (a straddle). On the next
    /// [`Self::shape_with`] a changed generation clears the table, so every key
    /// re-shapes against the newly-installed collection exactly once.
    install_generation: Cell<u64>,
}

impl MeasureMemo {
    /// A fresh, empty memo.
    pub(crate) fn new() -> Self {
        Self {
            table: std::cell::RefCell::new(SoftCache::new(MEASURE_CAPACITY)),
            hits: Cell::new(0),
            misses: Cell::new(0),
            // Seed to the CURRENT install generation so a memo constructed after
            // an install does not spuriously clear its (empty) table on first use.
            install_generation: Cell::new(openapp_text::font_install_generation()),
        }
    }

    /// A fresh memo behind a shared [`Rc`], for handing the same memo to
    /// both the layout-path closure and the shadow `measure_context`
    /// closure.
    pub(crate) fn shared() -> Rc<Self> {
        Rc::new(Self::new())
    }

    /// Shape `content` at `width` in `style` with `opts`, consulting the memo.
    ///
    /// On a HIT (same `(content, style, width-bucket, options)` already seen)
    /// return the stored `Size` **by value, bit-exactly** — never the bucket
    /// width (the `back_to_back` hit-path-corruption mutant). On a MISS build a
    /// fresh [`TextLayoutEngine`], shape ONCE at the genuine `width`
    /// (`None` → `f32::INFINITY` single-line, mirroring the pre-memo
    /// closure) **through `layout_with_paragraph_options`** so the reserved
    /// box honors the SAME `max_lines` / `ellipsis` / `line_height` the paint
    /// pass applies, store, and return. The stored `Size` is exactly the
    /// shaped `Size`, so the memo is correctness-transparent.
    ///
    /// **Measure == paint.** The `opts` are threaded here and folded into the
    /// [`MemoKey`]: shaping through `ParagraphOptions::default()` instead would
    /// make Taffy reserve the UNCAPPED / 1×-spaced box while paint draws the
    /// CLAMPED / re-spaced one (a `max_lines(2)` would over-reserve ~8.5×; a
    /// `line_height(2.0)` would under-reserve and overflow siblings). A cap /
    /// line-height change is a miss (never served the stale uncapped `Size`).
    /// The default (`ParagraphOptions::default()`) path shapes exactly as the
    /// plain `layout()` forward does.
    pub(crate) fn shape_with(
        &self,
        content: &str,
        style: &TextEngineStyle,
        width: Option<f32>,
        opts: ParagraphOptions,
    ) -> openapp_widget::Measured {
        self.shape_with_builder(content, style, width, opts, || {
            let paragraph = TextLayoutEngine::new().layout_with_paragraph_options(
                content,
                style,
                width.unwrap_or(f32::INFINITY),
                opts,
                crate::typography::MEASURE_FALLBACK,
            );
            openapp_widget::Measured::new(paragraph.intrinsic_size())
                .with_first_baseline(paragraph.first_baseline())
        })
    }

    /// Use the same key, generation fence and bounded memo for an exact existing
    /// measurement producer (the line-box fast-path oracle). Each memo owner
    /// supplies one builder, so incompatible producers never share an instance.
    pub(crate) fn shape_with_builder(
        &self,
        content: &str,
        style: &TextEngineStyle,
        width: Option<f32>,
        opts: ParagraphOptions,
        build: impl FnOnce() -> openapp_widget::Measured,
    ) -> openapp_widget::Measured {
        // G117 / D8 — an app-wide font install bumps the install generation.
        // Because a stored `Size` was shaped under whatever collection was
        // installed at insertion time, a face-changing install must invalidate
        // the whole table: which face a family resolves to is not part of the
        // key. Sync-and-clear BEFORE the lookup so the very first query after an
        // install is a guaranteed miss, re-shaping against the new collection.
        let install_gen = openapp_text::font_install_generation();
        if self.install_generation.get() != install_gen {
            *self.table.borrow_mut() = SoftCache::new(MEASURE_CAPACITY);
            self.install_generation.set(install_gen);
        }
        let key = MemoKey {
            content: content.to_owned(),
            shaping: ShapingKey::new(style, &opts, crate::typography::MEASURE_FALLBACK),
            width: WidthBucket::of(width),
        };
        if let Some(size) = self.table.borrow_mut().get(&key) {
            self.hits.set(self.hits.get().saturating_add(1));
            // By VALUE — the stored shaped Size, NOT the bucket width.
            return *size;
        }
        let size = build();
        self.misses.set(self.misses.get().saturating_add(1));
        self.table.borrow_mut().insert(key, size);
        size
    }

    /// Cumulative memo hits since construction. Saturating at `u64::MAX`.
    /// Test-support accessor (precedent: `PaintCache::hits`,
    /// `openapp-paint/src/cache.rs:355-363`).
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn hits(&self) -> u64 {
        self.hits.get()
    }

    /// Cumulative memo misses since construction. Saturating at `u64::MAX`.
    /// Test-support accessor (precedent: `PaintCache::misses`).
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn misses(&self) -> u64 {
        self.misses.get()
    }
}
