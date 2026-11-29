//! Sparse LU factorization with scaled partial pivoting.
//!
//! Rows are kept as sorted `(column, value)` coordinates in a virtual row
//! order. A column index records which rows currently hold a coordinate in
//! that column, so a pivot search only visits candidate rows instead of
//! scanning the whole matrix. Elimination creates fill coordinates only where
//! the pivot row has a nonzero to the right of the pivot column.
//!
//! Factorization is a genuine (unit lower-triangular `L`, upper-triangular
//! `U`) decomposition of a row-permuted matrix `P A = L U`. No column
//! permutation is used: the unknowns are numbered by net and constrained
//! branch order. `L` multipliers are stored per physical row together with
//! the pivot position where they were created; `U` is stored in the surviving
//! row coordinates. The solve then performs forward substitution
//! (`L y = P b`) followed by back substitution (`U x = y`).

use std::ops::{Add, Div, Mul, Sub};

use super::{finite, DcError, Matrix};

pub(crate) trait Scalar:
    Copy
    + Default
    + PartialEq
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
{
    fn magnitude(self) -> f64;
    fn checked(self) -> Result<Self, DcError>;
}

impl Scalar for f64 {
    fn magnitude(self) -> f64 {
        self.abs()
    }
    fn checked(self) -> Result<Self, DcError> {
        finite(self)
    }
}

/// Bounds keep pathological fill-in from exhausting memory. They are generous
/// relative to the bounded benchmarks and tests in this crate.
const MAX_DIMENSION: usize = 250_000;
const MAX_COORDINATES: usize = 2_000_000;

type Coordinate<S> = (usize, S);

pub(super) type Sparse = SparseMatrix<f64>;

#[derive(Clone)]
pub(crate) struct SparseMatrix<S> {
    /// `upper[id]` holds the row's current (assembled or factored)
    /// coordinates, sorted by column. After factorization the first
    /// coordinate of the row at position `p` is its pivot `(p, value)`.
    upper: Vec<Vec<Coordinate<S>>>,
    /// Original right-hand side in physical row order.
    rhs: Vec<S>,
    /// `lower[id]` holds `(pivot_position, multiplier)` pairs for the unit
    /// lower-triangular factor, in increasing pivot-position order.
    lower: Vec<Vec<Coordinate<S>>>,
    /// `column_rows[j]` lists physical rows holding a coordinate in column j.
    /// Pivoted rows are skipped during pivot search.
    column_rows: Vec<Vec<usize>>,
    /// Largest absolute coefficient of each assembled row (excluding RHS),
    /// used as the static scale in scaled partial pivoting.
    scale: Vec<f64>,
    /// `order[p]` is the physical row that occupies pivot position p.
    order: Vec<usize>,
    /// `position[id]` is the current pivot position of physical row id.
    position: Vec<usize>,
    /// Number of coordinates ever created (stamps plus fill).
    created: usize,
    limit: usize,
}

impl<S: Scalar> SparseMatrix<S> {
    /// Insert a new coordinate at a known sorted position, updating the
    /// column index and the memory guard.
    fn insert(&mut self, id: usize, at: usize, column: usize, value: S) -> Result<(), DcError> {
        if self.created == self.limit {
            return Err(DcError::MatrixTooLarge);
        }
        let row = &mut self.upper[id];
        let members = &mut self.column_rows[column];
        row.try_reserve(1).map_err(|_| DcError::MatrixTooLarge)?;
        members
            .try_reserve(1)
            .map_err(|_| DcError::MatrixTooLarge)?;
        row.insert(at, (column, value));
        members.push(id);
        self.created += 1;
        Ok(())
    }

    /// Factorize `P A = L U` and solve with scaled partial pivoting.
    pub(crate) fn solve(mut self) -> Result<Vec<S>, DcError> {
        let n = self.order.len();

        // Static row equilibration scale. The RHS is deliberately excluded:
        // scaling it would not change the pivot decision but could overflow
        // for large source values.
        for id in 0..n {
            let largest = self.upper[id]
                .iter()
                .try_fold(0.0_f64, |max, &(_, x)| Ok(max.max(finite(x.magnitude())?)))?;
            self.scale[id] = largest;
        }

        // The same relative tolerance as the dense baseline. After static
        // row scaling, |a| / scale <= EPSILON * n is the pivot cutoff.
        let tolerance = f64::EPSILON * n as f64;

        for k in 0..n {
            let members = std::mem::take(&mut self.column_rows[k]);
            let mut best = (0.0_f64, k); // (scaled magnitude, position)
            for &id in &members {
                let pos = self.position[id];
                if pos < k {
                    continue; // Already used as a pivot row.
                }
                let at = match self.upper[id].binary_search_by_key(&k, |&(c, _)| c) {
                    Ok(at) => at,
                    Err(_) => continue,
                };
                let value = self.upper[id][at].1;
                let ratio = if self.scale[id] == 0.0 {
                    0.0
                } else {
                    finite(value.magnitude() / self.scale[id])?
                };
                // Strict comparison keeps the lowest current position on
                // ties, independent of column-index insertion order.
                if ratio > best.0 || (ratio == best.0 && pos < best.1) {
                    best = (ratio, pos);
                }
            }
            if best.0 <= tolerance {
                return Err(DcError::Singular { column: k });
            }

            // Move the chosen row into position k. Both the permutation and
            // the inverse permutation must stay consistent afterwards.
            let pivot_pos = best.1;
            let pivot_id = self.order[pivot_pos];
            // Capture the displaced row before swapping: after the swap
            // `order[k]` is the pivot row itself.
            let displaced_id = self.order[k];
            self.order.swap(k, pivot_pos);
            self.position[pivot_id] = k;
            self.position[displaced_id] = pivot_pos;

            let pivot_at = self.upper[pivot_id]
                .binary_search_by_key(&k, |&(c, _)| c)
                .expect("pivot candidate has a coordinate in its pivot column");
            let diagonal = self.upper[pivot_id][pivot_at].1;
            // Clone the pivot tail: the pivot row itself must not be modified
            // while other rows are updated.
            let tail: Vec<Coordinate<S>> = self.upper[pivot_id][pivot_at + 1..].to_vec();

            for &id in &members {
                let pos = self.position[id];
                if pos <= k {
                    continue; // Pivot row (or an already pivoted row).
                }
                let at = match self.upper[id].binary_search_by_key(&k, |&(c, _)| c) {
                    Ok(at) => at,
                    Err(_) => continue,
                };
                let value = self.upper[id][at].1;
                let factor = (value / diagonal).checked()?;
                // Column k is eliminated from this row.
                self.upper[id].remove(at);
                if factor == S::default() {
                    continue;
                }
                self.lower[id].push((k, factor));
                for &(column, pivot_value) in &tail {
                    if pivot_value == S::default() {
                        continue;
                    }
                    // Resolve the destination before borrowing the row
                    // mutably: a new coordinate needs `&mut self` to update
                    // the column index and the allocation guard.
                    let destination = self.upper[id].binary_search_by_key(&column, |&(c, _)| c);
                    match destination {
                        Ok(dest) => {
                            self.upper[id][dest].1 =
                                (self.upper[id][dest].1 - factor * pivot_value).checked()?;
                        }
                        Err(dest) => {
                            let x = (S::default() - factor * pivot_value).checked()?;
                            if x != S::default() {
                                self.insert(id, dest, column, x)?;
                            }
                        }
                    }
                }
            }
        }

        // Forward substitution: L y = P b. L is unit lower triangular, and
        // each multiplier is keyed by the pivot position where it was formed.
        let mut y = vec![S::default(); n];
        for p in 0..n {
            let id = self.order[p];
            let mut value = self.rhs[id].checked()?;
            for &(k, factor) in &self.lower[id] {
                value = (value - factor * y[k]).checked()?;
            }
            y[p] = value;
        }

        // Back substitution: U x = y. Row pivoting keeps variable j in column
        // j, so x is indexed by column without a permutation vector.
        let mut x = vec![S::default(); n];
        for p in (0..n).rev() {
            let row = &self.upper[self.order[p]];
            let &(pivot_column, pivot) = row.first().ok_or(DcError::Singular { column: p })?;
            debug_assert_eq!(pivot_column, p);
            let mut value = y[p];
            for &(column, coefficient) in &row[1..] {
                value = (value - coefficient * x[column]).checked()?;
            }
            x[p] = (value / pivot).checked()?;
        }
        Ok(x)
    }
}

impl<S: Scalar> SparseMatrix<S> {
    pub(crate) fn new(n: usize) -> Result<Self, DcError> {
        if n > MAX_DIMENSION {
            return Err(DcError::MatrixTooLarge);
        }
        let mut upper = Vec::new();
        let mut rhs = Vec::new();
        let mut lower = Vec::new();
        let mut column_rows = Vec::new();
        let mut scale = Vec::new();
        let mut order = Vec::new();
        let mut position = Vec::new();
        upper
            .try_reserve_exact(n)
            .map_err(|_| DcError::MatrixTooLarge)?;
        rhs.try_reserve_exact(n)
            .map_err(|_| DcError::MatrixTooLarge)?;
        lower
            .try_reserve_exact(n)
            .map_err(|_| DcError::MatrixTooLarge)?;
        column_rows
            .try_reserve_exact(n)
            .map_err(|_| DcError::MatrixTooLarge)?;
        scale
            .try_reserve_exact(n)
            .map_err(|_| DcError::MatrixTooLarge)?;
        order
            .try_reserve_exact(n)
            .map_err(|_| DcError::MatrixTooLarge)?;
        position
            .try_reserve_exact(n)
            .map_err(|_| DcError::MatrixTooLarge)?;
        upper.resize_with(n, Vec::new);
        rhs.resize(n, S::default());
        lower.resize_with(n, Vec::new);
        column_rows.resize_with(n, Vec::new);
        scale.resize(n, 0.0);
        order.extend(0..n);
        position.extend(0..n);
        Ok(Self {
            upper,
            rhs,
            lower,
            column_rows,
            scale,
            order,
            position,
            created: 0,
            limit: MAX_COORDINATES,
        })
    }

    pub(crate) fn add(&mut self, row: usize, column: usize, x: S) -> Result<(), DcError> {
        if column == self.upper.len() {
            // The augmented RHS column.
            self.rhs[row] = (self.rhs[row] + x).checked()?;
            return Ok(());
        }
        let entries = &mut self.upper[row];
        match entries.binary_search_by_key(&column, |&(c, _)| c) {
            Ok(at) => entries[at].1 = (entries[at].1 + x).checked()?,
            Err(at) => self.insert(row, at, column, x.checked()?)?,
        }
        Ok(())
    }

    /// Resolve a coordinate after all structural stamps have been inserted.
    pub(crate) fn slot(&self, row: usize, column: usize) -> usize {
        if column == self.upper.len() {
            return usize::MAX;
        }
        self.upper[row]
            .binary_search_by_key(&column, |&(c, _)| c)
            .expect("stamp coordinate was registered")
    }

    /// Add a numeric stamp at a previously resolved slot, before factorization.
    pub(crate) fn add_at(&mut self, row: usize, slot: usize, value: S) -> Result<(), DcError> {
        let entry = if slot == usize::MAX {
            &mut self.rhs[row]
        } else {
            &mut self.upper[row][slot].1
        };
        *entry = (*entry + value).checked()?;
        Ok(())
    }
}

impl Matrix for Sparse {
    fn new(n: usize) -> Result<Self, DcError> {
        Self::new(n)
    }

    fn add(&mut self, row: usize, column: usize, x: f64) -> Result<(), DcError> {
        self.add(row, column, x)
    }

    fn solve(self) -> Result<Vec<f64>, DcError> {
        self.solve()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(rows: &[(usize, usize, f64)], rhs: &[(usize, f64)], n: usize) -> Sparse {
        let mut m = Sparse::new(n).unwrap();
        for &(i, j, x) in rows {
            m.add(i, j, x).unwrap();
        }
        for &(i, x) in rhs {
            m.add(i, n, x).unwrap();
        }
        m
    }

    #[test]
    fn factorizes_with_row_pivoting_and_fill() {
        // Pivoting on row 1 creates a fill coordinate in column 2 of row 0.
        let rows = [
            (0, 0, 1.0),
            (0, 1, 2.0),
            (1, 0, 3.0),
            (1, 2, 4.0),
            (2, 2, 5.0),
        ];
        let mut limited = stamp(&rows, &[(0, 1.0), (1, 2.0), (2, 3.0)], 3);
        assert_eq!(limited.created, 5);
        // Five stamps are not enough: elimination must create a fill entry.
        limited.limit = 5;
        assert_eq!(limited.solve(), Err(DcError::MatrixTooLarge));
        let m = stamp(&rows, &[(0, 1.0), (1, 2.0), (2, 3.0)], 3);
        let x = m.solve().unwrap();
        // x = A^-1 b, verified by substitution below rather than a copy of
        // the solver's own output.
        let a = [[1.0, 2.0, 0.0], [3.0, 0.0, 4.0], [0.0, 0.0, 5.0]];
        for i in 0..x.len() {
            let residual: f64 = a[i]
                .iter()
                .zip(&x)
                .map(|(&coeff, &xj)| coeff * xj)
                .sum::<f64>()
                - [1.0, 2.0, 3.0][i];
            assert!(residual.abs() < 1e-12, "row {i} residual {residual:e}");
        }
    }

    #[test]
    fn detects_a_singular_column_after_row_pivoting() {
        // Row 1 duplicates row 0, so column 1 has no independent pivot.
        let rows = [(0, 0, 1.0), (0, 1, 1.0), (1, 0, 1.0), (1, 1, 1.0)];
        let m = stamp(&rows, &[(0, 1.0), (1, 2.0)], 2);
        assert_eq!(m.solve(), Err(DcError::Singular { column: 1 }));
    }

    #[test]
    fn enforces_dimension_and_coordinate_bounds() {
        assert!(matches!(
            Sparse::new(MAX_DIMENSION + 1),
            Err(DcError::MatrixTooLarge)
        ));
        let mut m = Sparse::new(3).unwrap();
        m.limit = 2;
        // Three distinct coordinates exceed the injected limit.
        m.add(0, 0, 1.0).unwrap();
        m.add(1, 1, 1.0).unwrap();
        assert_eq!(m.add(2, 2, 1.0), Err(DcError::MatrixTooLarge));
    }
}
