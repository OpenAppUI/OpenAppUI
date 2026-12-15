//! [`GridTrack`] — the track vocabulary `Grid::columns` / `Grid::rows` speak.

/// Track sizing for grid columns / rows.
///
/// The `Grid` widget's `columns` / `rows` take a list of tracks. The enum is
/// `#[non_exhaustive]` so further tracks (`Percent`, `MinContent`,
/// `MaxContent`) can be added without breaking downstream `match` arms.
#[non_exhaustive]
#[derive(Clone, Debug)]
pub enum GridTrack {
    /// Fixed width in logical pixels.
    Px(f32),
    /// Fractional unit — proportional to the remaining free space.
    Fr(f32),
    /// Sized to the intrinsic content.
    Auto,
    /// Bounded by `(min, max)` tracks.
    MinMax(Box<GridTrack>, Box<GridTrack>),
}

/// FIX-1 — iterative `Drop` so freeing a deeply-nested
/// `MinMax(Box<GridTrack>, …)` tower does NOT recurse on the stack.
///
/// The compiler-derived `Drop` glue for a recursive `Box`-of-self enum is
/// itself recursive: dropping a `MinMax` drops its boxed children, which
/// drops *their* boxed children, … so an adversarial tower of depth ~200k
/// overflows the stack (SIGABRT, **uncatchable** by `catch_unwind`) even
/// if every read path is depth-bounded. This impl dismantles the tower
/// with an explicit heap work-stack: each `MinMax` node's boxed children
/// are moved out (the node is left holding the non-recursive `Auto`
/// placeholder, whose own drop is trivial) and pushed onto the stack to be
/// processed in turn, so the maximum live stack frame is constant
/// regardless of nesting depth. Leaf variants (`Px`/`Fr`/`Auto`) carry no
/// owned heap, so this only ever unwinds `MinMax` chains.
impl Drop for GridTrack {
    fn drop(&mut self) {
        // Only the recursive variant owns children to unwind. Because
        // `GridTrack` implements `Drop`, its fields cannot be moved out by
        // destructuring; instead each `MinMax` node has its two boxed
        // children's CONTENTS swapped out with the non-recursive `Auto`
        // placeholder (via `mem::replace` through `&mut **box`), and the
        // extracted children are pushed onto a heap work-stack. Every node
        // is thus emptied to a leaf before it is dropped, so no drop ever
        // recurses — the live stack depth is O(1) regardless of nesting.
        let mut stack: Vec<GridTrack> = Vec::new();
        if let GridTrack::MinMax(a, b) = self {
            stack.push(core::mem::replace(a.as_mut(), GridTrack::Auto));
            stack.push(core::mem::replace(b.as_mut(), GridTrack::Auto));
        }
        while let Some(mut node) = stack.pop() {
            if let GridTrack::MinMax(a, b) = &mut node {
                stack.push(core::mem::replace(a.as_mut(), GridTrack::Auto));
                stack.push(core::mem::replace(b.as_mut(), GridTrack::Auto));
            }
            // `node` is now a leaf (`Auto`) or already-emptied `MinMax`
            // (both boxes hold `Auto`); dropping it here frees only the
            // two box allocations, never recursing.
        }
    }
}
