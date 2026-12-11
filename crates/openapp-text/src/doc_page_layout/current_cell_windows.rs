//! Current native cell windows over fixed committed physical destinations.
use super::*;

/// One existing physical row allocation used by a current native cell preview.
///
/// Its height is fixed by the committed table and page geometry. Preparing a
/// replacement story through [`prepare_current_cell_windows`] consumes these
/// destinations without moving the original rows or allocating another page.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct CurrentCellDestination {
    /// Existing physical row height, including the resolved top and bottom cell insets.
    pub row_height: f32,
}

impl CurrentCellDestination {
    /// A fixed destination row `row_height` tall, insets included.
    pub fn new(row_height: f32) -> Self {
        Self { row_height }
    }
}

/// Prepared current paragraph windows assigned to one existing physical row.
///
/// `destination` indexes the caller's fixed [`CurrentCellDestination`] sequence,
/// and `paragraphs` retains native source membership for that occurrence. An
/// empty list denotes a completed current story at this slot; it never requests
/// replay of the original committed text.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct CurrentCellPiece {
    /// Index in the caller's unchanged physical destination sequence.
    pub destination: usize,
    /// Current paragraph/line windows. Empty means no current story remains;
    /// it never requests replay of the original committed paragraph.
    pub paragraphs: Vec<TableParagraphPiece>,
}

/// Whether a prepared current cell story fits its existing physical destinations.
///
/// A remaining native tail is assigned once to the final destination through
/// [`Self::OverflowOnce`]. This result preserves source and caret/IME reachability;
/// painting still uses its separate physical clip and does not truncate the
/// retained native source windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrentCellTerminal {
    /// All current native lines fit the existing physical row destinations.
    Complete,
    /// Every remaining current native line belongs once to the final existing
    /// destination. Its true extent may exceed the separate physical paint clip.
    OverflowOnce {
        /// Final existing destination containing the complete current tail.
        destination: usize,
    },
}

/// Immutable result for one original cell from [`prepare_current_cell_windows`].
///
/// Pieces preserve the caller's fixed destination order, including empty slots
/// after completion, while `terminal` records the final overflow allocation.
/// Retain this value with the same accepted current/preedit shape so painting,
/// hit testing, caret, IME and accessibility borrow matching native geometry.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct CurrentCellWindows {
    /// Original source cell; no provisional model owner is created.
    pub cell: CellAddr,
    /// One entry per supplied fixed destination, including completed blanks.
    pub pieces: Vec<CurrentCellPiece>,
    /// Explicit fit or final-destination native overflow, never an unplaced tail.
    pub terminal: CurrentCellTerminal,
}

/// Prepare current native windows without shaping, measuring or changing pages.
///
/// `current` contains the already prepared native replacement paragraph in the
/// original cell story. `destinations` is that original body's existing ordered
/// physical row sequence; repeated-header copies are separate occurrences and
/// must not be appended to this consumption stream. The caller retains this
/// result in the SAME cache as the current native paragraph. Queries only borrow
/// it. Parent column/table and page clips remain independent of native
/// source membership, full object slots and true overflow caret/IME/AX geometry.
pub fn prepare_current_cell_windows(
    block: crate::BlockId,
    addr: CellAddr,
    current: &TableCellLayout,
    destinations: &[CurrentCellDestination],
) -> Result<CurrentCellWindows, crate::PageRegionLayoutError> {
    prepare_current_cell_windows_reflow(block, addr, current, destinations, |_, _, cell| {
        Some((cell.clone(), false))
    })
    .map(|(windows, _)| windows)
}

/// Same current native progress owner, with lexical native preparation at a
/// real destination width change. It exposes neither a public callback nor a
/// second paginator. Source positions come from the existing CellProgress.
pub(crate) fn prepare_current_cell_windows_reflow(
    block: crate::BlockId,
    addr: CellAddr,
    current: &TableCellLayout,
    destinations: &[CurrentCellDestination],
    mut reflow: impl FnMut(
        usize,
        Option<crate::doc_layout::CellSourceWindow>,
        &TableCellLayout,
    ) -> Option<(TableCellLayout, bool)>,
) -> Result<(CurrentCellWindows, Vec<TableCellLayout>), crate::PageRegionLayoutError> {
    let invalid = || crate::PageRegionLayoutError::InvalidTableProgress {
        block,
        row: addr.row as usize,
    };
    if !prepared_cell_is_valid(current)
        || destinations.is_empty()
        || destinations
            .iter()
            .any(|slot| !slot.row_height.is_finite() || slot.row_height < 0.0)
    {
        return Err(invalid());
    }
    let mut current = current.clone();
    let mut cursor = CellProgress::new(&current);
    let mut sources = Vec::with_capacity(destinations.len());
    let mut started = false;
    let mut pieces = Vec::with_capacity(destinations.len());
    let mut terminal = CurrentCellTerminal::Complete;
    for (destination, slot) in destinations.iter().enumerate() {
        if cursor.phase == CellPhase::Complete {
            sources.push(current.clone());
            pieces.push(CurrentCellPiece {
                destination,
                paragraphs: Vec::new(),
            });
            continue;
        }
        let window = cursor
            .flow_window(addr.row as usize, addr.col as usize, &current)
            .ok_or_else(invalid)?;
        let (next, rebase) = reflow(destination, window, &current).ok_or_else(invalid)?;
        if !prepared_cell_is_valid(&next) {
            return Err(invalid());
        }
        current = next;
        if rebase {
            cursor.rebase_flow_lines(&current);
        }
        sources.push(current.clone());
        let available = (slot.row_height - current.vertical_inset()).max(0.0);
        // Current source may leave an early fixed destination blank when an
        // indivisible native line cannot fit. Only the FINAL destination gets
        // the selected unbounded terminal window; no earlier line overflows.
        let trial = advance_cell(
            &current,
            cursor,
            available,
            available,
            CellAdvanceContext {
                fresh_body: false,
                continuing: started,
                terminal_overflow: false,
                page_start: None,
            },
            NATIVE_LINE_FIT_EPSILON,
        )
        .ok_or_else(invalid)?;
        let last = destination + 1 == destinations.len();
        let advanced = if last && trial.next.phase != CellPhase::Complete {
            terminal = CurrentCellTerminal::OverflowOnce { destination };
            let tail = advance_cell(
                &current,
                cursor,
                f32::MAX,
                available,
                CellAdvanceContext {
                    fresh_body: false,
                    continuing: started,
                    terminal_overflow: true,
                    page_start: None,
                },
                NATIVE_LINE_FIT_EPSILON,
            )
            .ok_or_else(invalid)?;
            if tail.next.phase != CellPhase::Complete {
                return Err(invalid());
            }
            tail
        } else {
            trial
        };
        started |= advanced.next != cursor;
        cursor = advanced.next;
        pieces.push(CurrentCellPiece {
            destination,
            paragraphs: advanced.paragraphs,
        });
    }
    if cursor.phase != CellPhase::Complete {
        return Err(invalid());
    }
    Ok((
        CurrentCellWindows {
            cell: addr,
            pieces,
            terminal,
        },
        sources,
    ))
}
