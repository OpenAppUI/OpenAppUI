use crate::{CellKind, CellValue};
use std::rc::Rc;

/// A field's durable identity: the number an application persists in its
/// [`PivotSpec`]. [`PivotFields::field`] numbers fields `1..` in declaration
/// order; keep that order (append new fields at the end) so stored specs
/// stay valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PivotFieldId(u64);
impl PivotFieldId {
    /// The field numbered `id`, e.g. read back from a persisted spec.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The persisted number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
/// A measure's durable identity, independent of its label and source field.
/// [`PivotSpec::count`] / [`PivotSpec::measure`] number measures `1..` in
/// declaration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PivotMeasureId(u64);
impl PivotMeasureId {
    /// The measure numbered `id`, e.g. read back from a persisted spec.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The persisted number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
/// A group row of a [`crate::PivotModel`]'s tree. Interned by the model:
/// stable while its group survives, never reused, session-local (persist a
/// row by its [`PivotRow::path`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PivotNodeId(pub(crate) u64);
impl PivotNodeId {
    /// The grand-total row, the tree's root.
    pub const GRAND_TOTAL: Self = Self(1);
    /// The interned number, e.g. for an accessibility identifier.
    pub const fn get(self) -> u64 {
        self.0
    }
}
/// A generated value column (one observed column tuple and measure).
/// Interned by the model: stable while it survives, never reused, session-local.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PivotColumnId(pub(crate) u64);
impl PivotColumnId {
    /// The interned number, e.g. for an accessibility identifier.
    pub const fn get(self) -> u64 {
        self.0
    }
}
/// A value a [`PivotFields::field`] reader returns: its [`CellKind`] is the
/// field's kind, `None` (through `Option<V>`) a domain-missing value.
///
/// Implemented for `String`, `&'static str`, `bool`, `f32`, `f64` and the
/// integers that fit an `i64` without loss (`i8`..`i64`, `u8`..`u32`). There
/// is no impl for `u64`, `usize` or `isize`: an integer cell is an `i64`, so
/// such a reader converts explicitly (`|r| i64::try_from(r.count).ok()`). A
/// record's key is not a field value and may be any type, `u64` included.
pub trait PivotFieldValue: pivot_field_value_sealed::Sealed {
    /// The kind of every nonmissing value.
    const KIND: CellKind;
    /// The value as a cell; `None` is domain missing.
    fn into_cell(self) -> Option<CellValue>;
}
mod pivot_field_value_sealed {
    pub trait Sealed {}
}
macro_rules! pivot_field_value {
    ($($t:ty => $kind:ident),* $(,)?) => {$(
        impl pivot_field_value_sealed::Sealed for $t {}
        impl PivotFieldValue for $t {
            const KIND: CellKind = CellKind::$kind;
            fn into_cell(self) -> Option<CellValue> {
                Some(self.into())
            }
        }
    )*};
}
pivot_field_value!(
    String => Text,
    &'static str => Text,
    i8 => Int,
    i16 => Int,
    i32 => Int,
    i64 => Int,
    u8 => Int,
    u16 => Int,
    u32 => Int,
    f32 => Float,
    f64 => Float,
    bool => Bool,
);
impl<V: PivotFieldValue> pivot_field_value_sealed::Sealed for Option<V> {}
impl<V: PivotFieldValue> PivotFieldValue for Option<V> {
    const KIND: CellKind = V::KIND;
    fn into_cell(self) -> Option<CellValue> {
        self.and_then(V::into_cell)
    }
}
type Reader<T> = Rc<dyn Fn(&T) -> Option<CellValue>>;
/// A source's fields, each declared once with its reader. Pass to
/// [`crate::PivotModel::from_fields`].
///
/// ```
/// use openapp_model::{PivotFieldId, PivotFields};
///
/// struct Sale {
///     region: String,
///     amount: f64,
/// }
///
/// let mut fields = PivotFields::new();
/// let region = fields.field("Region", |s: &Sale| s.region.clone());
/// let revenue = fields.field("Revenue", |s: &Sale| s.amount);
/// // Ids are numbered from 1 in declaration order.
/// assert_eq!((region, revenue), (PivotFieldId::new(1), PivotFieldId::new(2)));
/// assert_eq!(fields.fields().len(), 2);
/// ```
pub struct PivotFields<T> {
    pub(crate) fields: Vec<PivotField>,
    pub(crate) readers: Vec<Reader<T>>,
}
impl<T> Default for PivotFields<T> {
    fn default() -> Self {
        Self {
            fields: Vec::new(),
            readers: Vec::new(),
        }
    }
}
impl<T> PivotFields<T> {
    /// No fields yet.
    pub fn new() -> Self {
        Self::default()
    }
    /// Declare a field read by `reader`; its kind follows the reader's value
    /// type. Returns its id, the next number in declaration order.
    pub fn field<V: PivotFieldValue>(
        &mut self,
        label: impl Into<String>,
        reader: impl Fn(&T) -> V + 'static,
    ) -> PivotFieldId {
        let id = PivotFieldId(self.fields.len() as u64 + 1);
        self.fields.push(PivotField::new(id, label, V::KIND));
        self.readers
            .push(Rc::new(move |item| reader(item).into_cell()));
        id
    }
    /// The declared fields, in declaration order.
    pub fn fields(&self) -> &[PivotField] {
        &self.fields
    }
    /// Read field `id` of `item`: `None` for a domain-missing value or an
    /// id this set did not declare.
    pub fn read(&self, item: &T, id: PivotFieldId) -> Option<CellValue> {
        let index = usize::try_from(id.0).ok()?.checked_sub(1)?;
        self.readers.get(index).and_then(|reader| reader(item))
    }
}

/// An explicitly extracted field. IDs, rather than labels, identify dimensions.
///
/// A [`PivotSpec`] names fields as row dimensions, column dimensions and the inputs of its [`PivotMeasure`]s.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PivotField {
    /// Durable application field ID.
    pub id: PivotFieldId,
    /// Presentation name; grouping never uses it as identity.
    pub label: String,
    /// Expected kind of nonmissing values.
    pub kind: CellKind,
}
impl PivotField {
    /// Describe one field of the source.
    pub fn new(id: PivotFieldId, label: impl Into<String>, kind: CellKind) -> Self {
        Self {
            id,
            label: label.into(),
            kind,
        }
    }
}
/// Built-in reducers. Means combine source sums/counts, not subgroup means.
///
/// `CountRows`, `CountValues`, `Sum`, `Minimum`, `Maximum` and `Mean`; chosen for each [`PivotMeasure`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PivotAggregate {
    /// All admitted rows, independent of missing measures.
    CountRows,
    /// Nonmissing field values.
    CountValues,
    /// Checked integer or finite floating sum.
    Sum,
    /// Same-kind scalar minimum.
    Minimum,
    /// Same-kind scalar maximum.
    Maximum,
    /// Numeric arithmetic mean, returned as a finite Float.
    Mean,
}
/// A generated value column's reducer and stable identity.
///
/// Built with [`PivotMeasure::new`] from a [`PivotAggregate`] and listed in a [`PivotSpec`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PivotMeasure {
    /// Durable identity independent of label and source field.
    pub id: PivotMeasureId,
    /// Source field, absent only for CountRows.
    pub field: Option<PivotFieldId>,
    /// Reducer.
    pub aggregate: PivotAggregate,
    /// Display name.
    pub label: String,
}
impl PivotMeasure {
    /// Describe a measure. Specification admission validates its field/kind.
    pub fn new(
        id: PivotMeasureId,
        label: impl Into<String>,
        field: Option<PivotFieldId>,
        aggregate: PivotAggregate,
    ) -> Self {
        Self {
            id,
            field,
            aggregate,
            label: label.into(),
        }
    }
}
/// Ordered row dimensions, column dimensions and measures.
///
/// Built with [`PivotSpec::new`]; its [`PivotMeasure`]s become the generated value columns.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PivotSpec {
    /// Nested row grouping, outermost first.
    pub rows: Vec<PivotFieldId>,
    /// Observed column tuples, outermost first.
    pub columns: Vec<PivotFieldId>,
    /// One or more independently identified reducers.
    pub measures: Vec<PivotMeasure>,
}
impl PivotSpec {
    /// Build a candidate specification; the model validates it atomically.
    pub fn new(
        rows: Vec<PivotFieldId>,
        columns: Vec<PivotFieldId>,
        measures: Vec<PivotMeasure>,
    ) -> Self {
        Self {
            rows,
            columns,
            measures,
        }
    }
    /// Group by `rows`, then `columns`, with no measures yet: add them with
    /// [`Self::count`] and [`Self::measure`].
    pub fn grouped(rows: Vec<PivotFieldId>, columns: Vec<PivotFieldId>) -> Self {
        Self::new(rows, columns, Vec::new())
    }
    fn next_measure(&self) -> PivotMeasureId {
        PivotMeasureId(self.measures.iter().map(|m| m.id.0).max().unwrap_or(0) + 1)
    }
    /// Add a row-count measure, numbered after the existing ones.
    #[must_use]
    pub fn count(mut self, label: impl Into<String>) -> Self {
        let id = self.next_measure();
        self.measures.push(PivotMeasure::new(
            id,
            label,
            None,
            PivotAggregate::CountRows,
        ));
        self
    }
    /// Add a measure reducing `field` with `aggregate`, numbered after the
    /// existing ones. (For a row count use [`Self::count`].)
    #[must_use]
    pub fn measure(
        mut self,
        label: impl Into<String>,
        aggregate: PivotAggregate,
        field: PivotFieldId,
    ) -> Self {
        let id = self.next_measure();
        self.measures
            .push(PivotMeasure::new(id, label, Some(field), aggregate));
        self
    }
}
/// Admission budgets, checked before allocating the aggregate matrix.
///
/// A specification whose result would exceed them is refused with a [`PivotError`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PivotLimits {
    /// Maximum source rows inspected, including table-filter rejects.
    pub source_rows: usize,
    /// Maximum group rows including the grand total.
    pub groups: usize,
    /// Maximum generated measure columns, including grand-total columns.
    pub columns: usize,
    /// Maximum group × generated-column cells.
    pub cells: usize,
    /// Maximum source-rows × grouping-prefixes × measures × column-targets work.
    pub work: usize,
}
impl Default for PivotLimits {
    fn default() -> Self {
        Self {
            source_rows: 100_000,
            groups: 10_000,
            columns: 256,
            cells: 1_000_000,
            work: 20_000_000,
        }
    }
}
/// A refused specification or an incomplete/invalid source rebuild.
///
/// It covers an invalid [`PivotSpec`], an exceeded [`PivotLimits`] budget and source values that cannot be aggregated; [`PivotStatus::Failed`] carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PivotError {
    /// Unknown/repeated IDs, invalid kinds or an empty measure specification.
    InvalidSpec,
    /// A source row, key or cell is not materialized.
    Unavailable,
    /// More source work or aggregate storage than the admitted budget.
    Limit,
    /// Two source rows share an identity.
    DuplicateKey,
    /// Extracted nonmissing data disagrees with its field kind.
    TypeMismatch,
    /// A key, input or computed floating result is not finite.
    NonFinite,
    /// An integer result or monotonic identity exceeds its range.
    Overflow,
    /// The source changed during extraction; no mixed snapshot was accepted.
    SourceChanged,
}
impl std::fmt::Display for PivotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidSpec => "Invalid pivot specification",
            Self::Unavailable => "Pivot source data is unavailable",
            Self::Limit => "Pivot admission limit exceeded",
            Self::DuplicateKey => "Duplicate pivot source identity",
            Self::TypeMismatch => "Pivot source value has the wrong kind",
            Self::NonFinite => "Nonfinite pivot value",
            Self::Overflow => "Pivot numeric or identity overflow",
            Self::SourceChanged => "Pivot source changed during extraction",
        })
    }
}
impl std::error::Error for PivotError {}
/// A cell distinguishes domain emptiness from a computed error.
///
/// `Value` holds a result, `Empty` means the source has nothing for the cell and `Error` carries why it could not be computed.
#[derive(Clone, Debug, PartialEq)]
pub enum PivotCell {
    /// An accepted typed scalar.
    Value(CellValue),
    /// No nonmissing measure contributes to this cell.
    Empty,
    /// Computation failed; never presented as zero.
    Error(PivotError),
}
/// The accepted output's completeness. A failure clears computed rows/columns.
///
/// `Ready` when the output is complete and `Failed`, with its [`PivotError`], when a rebuild was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PivotStatus {
    /// A complete accepted result from the current source/specification.
    Ready,
    /// The current source cannot produce a complete result.
    Failed(PivotError),
}
/// One observed column tuple and measure. IDs are session-local interned IDs.
///
/// A pivot generates one column for each observed tuple and [`PivotMeasure`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PivotColumn {
    /// Stable while this semantic tuple/measure survives; never reused.
    pub id: PivotColumnId,
    /// Structured field/value path; None means domain missing, not empty text.
    pub path: Vec<(PivotFieldId, Option<CellValue>)>,
    /// Reducer descriptor.
    pub measure: PivotMeasure,
    /// This column aggregates across all column tuples.
    pub grand_total: bool,
}
/// A tree row. An empty path denotes the named grand total.
///
/// [`PivotRow::cell`] reads the [`PivotCell`] under one column.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PivotRow {
    /// Structured dimension path, suitable for application persistence.
    pub path: Vec<(PivotFieldId, Option<CellValue>)>,
    /// Values keyed by generated column ID, in generated-column order.
    pub cells: Vec<(PivotColumnId, PivotCell)>,
}
impl PivotRow {
    /// Read a generated value by identity.
    pub fn cell(&self, column: PivotColumnId) -> Option<&PivotCell> {
        self.cells
            .iter()
            .find(|(id, _)| *id == column)
            .map(|(_, value)| value)
    }
}
