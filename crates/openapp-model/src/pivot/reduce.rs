use super::{PivotAggregate, PivotCell, PivotError};
use crate::CellValue;
#[derive(Default, Clone)]
pub(super) struct Reducer {
    rows: i64,
    count: i64,
    integer: i128,
    floating: f64,
    compensation: f64,
    value: Option<CellValue>,
    error: Option<PivotError>,
}
impl Reducer {
    pub fn push(&mut self, op: PivotAggregate, value: Option<&CellValue>) {
        self.rows += 1; // source admission bounds counts to <= i64::MAX
        let Some(value) = value else { return };
        self.count += 1;
        if matches!(op, PivotAggregate::Sum | PivotAggregate::Mean) {
            match value {
                CellValue::Int(v) => self.integer += i128::from(*v),
                CellValue::Float(v) => {
                    // Compensated summation reduces cancellation error. It never
                    // coerces integer inputs into floating accumulators.
                    let y = *v - self.compensation;
                    let sum = self.floating + y;
                    self.compensation = (sum - self.floating) - y;
                    self.floating = sum;
                    if !sum.is_finite() {
                        self.error = Some(PivotError::NonFinite);
                    }
                }
                _ => self.error = Some(PivotError::TypeMismatch),
            }
        }
        let replace = self.value.as_ref().is_none_or(|old| match op {
            PivotAggregate::Minimum => value.partial_cmp_same_kind(old).is_some_and(|o| o.is_lt()),
            PivotAggregate::Maximum => value.partial_cmp_same_kind(old).is_some_and(|o| o.is_gt()),
            _ => false,
        });
        if replace {
            self.value = Some(value.clone());
        }
    }
    pub fn finish(&self, op: PivotAggregate) -> PivotCell {
        use PivotAggregate::*;
        if let Some(e) = &self.error {
            return PivotCell::Error(e.clone());
        }
        let value = match op {
            CountRows => Some(CellValue::Int(self.rows)),
            CountValues => Some(CellValue::Int(self.count)),
            Minimum | Maximum => self.value.clone(),
            Sum | Mean if self.count == 0 => None,
            Sum => match self.value {
                Some(CellValue::Int(_)) => match i64::try_from(self.integer) {
                    Ok(v) => Some(CellValue::Int(v)),
                    Err(_) => return PivotCell::Error(PivotError::Overflow),
                },
                Some(CellValue::Float(_)) => Some(CellValue::Float(self.floating)),
                _ => return PivotCell::Error(PivotError::TypeMismatch),
            },
            Mean => Some(CellValue::Float(match self.value {
                Some(CellValue::Int(_)) => self.integer as f64 / self.count as f64,
                _ => self.floating / self.count as f64,
            })),
        };
        value.map_or(PivotCell::Empty, PivotCell::Value)
    }
}
