//! Bounded matrices of exact quantities in coherent SI units.

use super::{Ctx, Value, Vector, binary_quantity, cancelled, domain};
use crate::CalcError;
use crate::parser::{BinOp, Expr};
use crate::quantity::{Dim, Quantity, finite};
use crate::structures::MAX_MATRIX;

const SHAPE: CalcError = CalcError::Structure("matrix cells must fill a rectangle");
const POWER: CalcError = CalcError::Structure("a matrix supports only the powers T (transpose) and -1 (inverse)");

/// A rectangular grid of finite magnitudes in row order, all of one dimension.
#[derive(Debug, Clone, PartialEq)]
pub struct Matrix {
    rows: usize,
    cols: usize,
    values: Vec<f64>,
    dim: Dim,
}

impl Matrix {
    /// Builds a matrix from row-major magnitudes in coherent SI units.
    pub fn new(rows: usize, cols: usize, values: Vec<f64>, dim: Dim) -> Result<Self, CalcError> {
        check_shape(rows, cols, values.len())?;
        for &v in &values {
            finite(v)?;
        }
        Ok(Self { rows, cols, values, dim })
    }

    /// Number of rows.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Number of columns.
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// Magnitudes in coherent SI units, row by row.
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    /// The dimension shared by all cells.
    pub fn dim(&self) -> Dim {
        self.dim
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = Quantity> + '_ {
        self.values.iter().map(|&value| Quantity::new(value, self.dim))
    }

    pub(super) fn negate(mut self) -> Self {
        self.values.iter_mut().for_each(|value| *value = -*value);
        self
    }

    fn transpose(&self) -> Result<Self, CalcError> {
        let values = (0..self.cols).flat_map(|col| self.values.iter().skip(col).step_by(self.cols)).copied().collect();
        Self::new(self.cols, self.rows, values, self.dim)
    }

    pub(super) fn map_values(&self, dim: Dim, f: impl Fn(f64) -> f64) -> Result<Self, CalcError> {
        Self::new(self.rows, self.cols, self.values.iter().copied().map(f).collect(), dim)
    }

    fn product(&self, rhs: &Self) -> Result<Self, CalcError> {
        if self.cols != rhs.rows {
            return Err(CalcError::Structure("a matrix product needs as many left columns as right rows"));
        }
        let dim = self.dim.try_mul(rhs.dim)?;
        let right = rhs.transpose()?;
        let mut values = Vec::with_capacity(self.rows * rhs.cols);
        for row in self.values.chunks_exact(self.cols) {
            for col in right.values.chunks_exact(right.cols) {
                values.push(dot(row, col)?);
            }
        }
        Self::new(self.rows, rhs.cols, values, dim)
    }

    fn times_vector(&self, rhs: &Vector) -> Result<Vector, CalcError> {
        if self.cols != rhs.len() {
            return Err(CalcError::Structure("a matrix-vector product needs as many vector elements as matrix columns"));
        }
        for q in rhs.iter() {
            exact(q)?;
        }
        let dim = self.dim.try_mul(rhs.dim)?;
        let values = self.values.chunks_exact(self.cols).map(|row| dot(row, &rhs.values)).collect::<Result<_, _>>()?;
        Ok(Vector { values, uncertainties: None, dim })
    }

    /// Gaussian elimination with partial pivoting, retaining the whole-cell rounding rule.
    pub(super) fn determinant(&self) -> Result<Quantity, CalcError> {
        if self.rows != self.cols {
            return Err(CalcError::Structure("a determinant takes a square matrix, as many rows as columns"));
        }
        let n = self.rows;
        let dim = self.dim.try_pow(n as f64)?;
        let whole = self.values.iter().all(|v| v.fract() == 0.0);
        let mut rows = self.elimination_rows(false);
        let mut det = 1.0;
        for col in 0..n {
            let pivot = (col..n).max_by(|&a, &b| cell(&rows, a, col).abs().total_cmp(&cell(&rows, b, col).abs())).unwrap_or(col);
            if pivot != col {
                rows.swap(pivot, col);
                det = -det;
            }
            let p = cell(&rows, col, col);
            if p == 0.0 {
                return Ok(Quantity::new(0.0, dim));
            }
            det *= p;
            let (pivot_row, below) = rows.get_mut(col..).and_then(|rest| rest.split_first_mut()).ok_or(SHAPE)?;
            for row in below {
                let factor = row.get(col).copied().ok_or(SHAPE)? / p;
                for (value, &pivot) in row.iter_mut().zip(pivot_row.iter()).skip(col) {
                    *value = finite(*value - factor * pivot)?;
                }
            }
        }
        let rounded = det.round();
        if whole && (det - rounded).abs() <= 1e-9 * det.abs().max(1.0) {
            det = rounded;
        }
        Ok(Quantity::new(finite(det)?, dim))
    }

    /// Gauss-Jordan elimination on the matrix augmented with the identity.
    fn inverse(&self) -> Result<Self, CalcError> {
        if self.rows != self.cols {
            return Err(CalcError::Structure("a matrix inverse takes a square matrix"));
        }
        let n = self.rows;
        let dim = self.dim.try_pow(-1.0)?;
        let mut rows = self.elimination_rows(true);
        let mut scales: Vec<_> = self.values.chunks_exact(n).map(|row| row.iter().fold(0.0f64, |m, v| m.max(v.abs()))).collect();
        for col in 0..n {
            // Compare pivots relative to their original row size. This also detects zero pivots
            // left as rounding residuals without rejecting small diagonal entries in small rows.
            let score = |row| {
                let scale = scales.get(row).copied().unwrap_or(0.0);
                if scale == 0.0 { 0.0 } else { cell(&rows, row, col).abs() / scale }
            };
            let pivot = (col..n).max_by(|&a, &b| score(a).total_cmp(&score(b))).unwrap_or(col);
            if score(pivot) <= f64::EPSILON * n as f64 {
                return Err(CalcError::Structure("a singular matrix has no inverse"));
            }
            rows.swap(pivot, col);
            scales.swap(pivot, col);

            let (above, rest) = rows.split_at_mut(col);
            let (pivot, below) = rest.split_first_mut().ok_or(SHAPE)?;
            let p = pivot.get(col).copied().ok_or(SHAPE)?;
            for value in pivot.iter_mut().skip(col) {
                *value = finite(*value / p)?;
            }
            for row in above.iter_mut().chain(below) {
                let factor = row.get(col).copied().ok_or(SHAPE)?;
                for (value, &p) in row.iter_mut().zip(pivot.iter()).skip(col) {
                    *value = finite(*value - factor * p)?;
                }
            }
        }
        let inverse = rows.into_iter().flat_map(|row| row.into_iter().skip(n)).collect();
        Self::new(n, n, inverse, dim)
    }

    fn elimination_rows(&self, augmented: bool) -> Vec<Vec<f64>> {
        self.values
            .chunks_exact(self.cols)
            .enumerate()
            .map(|(i, cells)| {
                let mut row = cells.to_vec();
                if augmented {
                    row.extend((0..self.cols).map(|j| f64::from(i == j)));
                }
                row
            })
            .collect()
    }
}

fn cell(rows: &[Vec<f64>], row: usize, col: usize) -> f64 {
    rows.get(row).and_then(|values| values.get(col)).copied().unwrap_or(0.0)
}

fn check_shape(rows: usize, cols: usize, len: usize) -> Result<(), CalcError> {
    if rows > MAX_MATRIX || cols > MAX_MATRIX {
        return Err(CalcError::Structure("a matrix has at most 8 rows and columns"));
    }
    if rows == 0 || cols == 0 || rows * cols != len {
        return Err(SHAPE);
    }
    Ok(())
}

fn exact(q: Quantity) -> Result<(), CalcError> {
    if q.unc.is_some() {
        return Err(domain("uncertainty propagation: unsupported function; use val() explicitly"));
    }
    finite(q.value)?;
    Ok(())
}

fn dot(row: &[f64], col: &[f64]) -> Result<f64, CalcError> {
    row.iter().zip(col).try_fold(0.0, |sum, (&a, &b)| {
        let term = finite(a * b)?;
        Ok(cancelled(finite(sum + term)?, sum, term))
    })
}

impl Ctx<'_> {
    pub(super) fn matrix(&mut self, args: &[Expr]) -> Result<Matrix, CalcError> {
        let Some((Expr::Num(columns), cells)) = args.split_first() else {
            return Err(SHAPE);
        };
        if !(1.0..=MAX_MATRIX as f64).contains(columns) || columns.fract() != 0.0 {
            return Err(SHAPE);
        }
        let cols = *columns as usize;
        let rows = cells.len() / cols;
        check_shape(rows, cols, cells.len())?;
        let mut first: Option<Quantity> = None;
        let mut values = Vec::with_capacity(cells.len());
        for cell in cells {
            let q = self.eval(cell)?.expect_scalar()?;
            exact(q)?;
            if let Some(p) = first {
                p.same_dim(q, "form a matrix from")?;
            } else {
                first = Some(q);
            }
            values.push(q.value);
        }
        Matrix::new(rows, cols, values, first.map_or(Dim::NONE, |q| q.dim))
    }

    pub(super) fn matrix_power(&mut self, base: &Matrix, exponent: &Expr) -> Result<Value, CalcError> {
        if matches!(exponent, Expr::Name(name) if name == "T") {
            self.charge(base.values.len())?;
            return Ok(Value::Matrix(base.transpose()?));
        }
        let exponent = self.eval(exponent)?;
        if matches!(exponent, Value::Scalar(q) if q.value == -1.0 && q.unc.is_none() && q.dim.is_dimensionless()) {
            self.charge(base.rows * base.values.len())?;
            Ok(Value::Matrix(base.inverse()?))
        } else {
            Err(POWER)
        }
    }

    pub(super) fn matrix_binary(&mut self, op: BinOp, left: &Value, right: &Value) -> Result<Value, CalcError> {
        let matrix = match (op, left, right) {
            (BinOp::Add | BinOp::Sub, Value::Matrix(a), Value::Matrix(b)) => {
                if (a.rows, a.cols) != (b.rows, b.cols) {
                    return Err(CalcError::Structure("matrix addition and subtraction need matrices of the same shape"));
                }
                self.charge(a.values.len())?;
                let values = a
                    .iter()
                    .zip(b.iter())
                    .map(|(x, y)| binary_quantity(op, x, y, self.scope.uncertainty).map(|q| q.value))
                    .collect::<Result<_, _>>()?;
                Matrix::new(a.rows, a.cols, values, a.dim)?
            }
            (BinOp::Mul, Value::Matrix(a), Value::Matrix(b)) => {
                self.charge(a.values.len() * b.cols)?;
                a.product(b)?
            }
            (BinOp::Mul, Value::Matrix(a), Value::Vector(v)) => {
                self.charge(a.values.len())?;
                return Ok(Value::Vector(a.times_vector(v)?));
            }
            (BinOp::Mul, Value::Matrix(a), Value::Scalar(q)) | (BinOp::Mul, Value::Scalar(q), Value::Matrix(a)) => {
                self.charge(a.values.len())?;
                exact(*q)?;
                a.map_values(a.dim.try_mul(q.dim)?, |x| x * q.value)?
            }
            (BinOp::Div, Value::Matrix(a), Value::Scalar(q)) => {
                self.charge(a.values.len())?;
                exact(*q)?;
                if q.value == 0.0 {
                    return Err(CalcError::DivisionByZero);
                }
                a.map_values(a.dim.try_div(q.dim)?, |x| x / q.value)?
            }
            (BinOp::Pow, _, _) => return Err(POWER),
            _ => return Err(CalcError::Structure("matrix operands must match the operation: +, −, · or /")),
        };
        Ok(Value::Matrix(matrix))
    }
}
