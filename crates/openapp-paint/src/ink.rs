//! The ink log: what a frame drew, as device-space geometry.
//!
//! A retained raster target can move the pixels of a scrolled viewport instead
//! of repainting them, but only where every pixel inside the viewport either
//! belongs to the scrolled content or is known not to change under the move.
//! The log is the evidence: the runtime names the widget about to paint and
//! brackets each scroll viewport's content, and the painter records, for every
//! drawing operation, the device rectangle it can touch.
//!
//! The geometry is tracked independently of any canvas, so an operation that
//! lands in an offscreen layer is still logged in window device pixels.

/// An integer rectangle in window device pixels: `left <= x < right`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceRect {
    /// Left edge, inclusive.
    pub left: i32,
    /// Top edge, inclusive.
    pub top: i32,
    /// Right edge, exclusive.
    pub right: i32,
    /// Bottom edge, exclusive.
    pub bottom: i32,
}

impl DeviceRect {
    /// A rectangle from its edges.
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
    /// Whether no pixel lies inside.
    pub const fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
    /// Width in pixels; zero when empty.
    pub const fn width(self) -> i32 {
        if self.is_empty() {
            0
        } else {
            self.right - self.left
        }
    }
    /// Height in pixels; zero when empty.
    pub const fn height(self) -> i32 {
        if self.is_empty() {
            0
        } else {
            self.bottom - self.top
        }
    }
    /// The common part, or `None` when the two share no pixel.
    pub fn intersection(self, other: Self) -> Option<Self> {
        let rect = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (!rect.is_empty()).then_some(rect)
    }
    /// Whether every pixel of `other` lies inside. An empty `other` is contained.
    pub const fn contains(self, other: Self) -> bool {
        other.is_empty()
            || (self.left <= other.left
                && self.top <= other.top
                && self.right >= other.right
                && self.bottom >= other.bottom)
    }
    /// The rectangle moved by whole pixels, saturating at the integer range.
    pub const fn translated(self, dx: i32, dy: i32) -> Self {
        Self {
            left: self.left.saturating_add(dx),
            top: self.top.saturating_add(dy),
            right: self.right.saturating_add(dx),
            bottom: self.bottom.saturating_add(dy),
        }
    }
}

/// Which of a widget's paint entries is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InkPhase {
    /// The widget's own body, painted before its children.
    Body,
    /// Anything the widget paints after its children.
    OverChildren,
}

/// One entry of a frame's ink log, in paint order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InkEvent {
    /// The runtime is about to run this paint entry of this widget.
    Dispatch {
        /// The widget; zero is ink no widget owns.
        owner: u64,
        /// The entry.
        phase: InkPhase,
    },
    /// A drawing operation.
    Op {
        /// The widget whose entry issued it; zero when none was named.
        owner: u64,
        /// The entry that issued it.
        phase: InkPhase,
        /// Every pixel the operation can touch lies inside.
        outer: DeviceRect,
        /// No pixel inside is touched, when known.
        hole: Option<DeviceRect>,
        /// Every pixel inside is replaced by one opaque colour, when known.
        cover: Option<DeviceRect>,
    },
    /// The content of a scroll viewport starts.
    ScopeBegin {
        /// The viewport.
        key: u64,
        /// The exact device clip of the content, when it is one whole-pixel
        /// rectangle drawn straight into the window store. `None` means the
        /// viewport cannot be moved.
        clip: Option<DeviceRect>,
    },
    /// The content of the innermost open scroll viewport ends.
    ScopeEnd,
    /// Content that stays put inside its viewport starts (`true`) or ends.
    Pinned(bool),
}
