//! Sparse Gaussian elimination on row vectors with a live column index.

use super::{finite, DcError, Matrix};

const MAX_UNKNOWNS: usize = 250_000;
const MAX_COORDINATES: usize = 2_000_000;

type Entry = (usize, f64);

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
struct Row {
    coefficients: Vec<Entry>,
    rhs: f64,
}

#[cfg_attr(test, derive(Clone))]
pub(super) struct Sparse {
    rows: Vec<Row>,
    // Each column indexes all physical rows where an entry was created.
    // Pivoted rows and exact cancellations are filtered out when visited.
    columns: Vec<Vec<usize>>,
    created: usize,
    limit: usize,
}

fn allocate<T: Default>(n: usize) -> Result<Vec<T>, DcError> {
    let mut v = Vec::new();
    v.try_reserve_exact(n)
        .map_err(|_| DcError::MatrixTooLarge)?;
    v.resize_with(n, T::default);
    Ok(v)
}

impl Sparse {
    fn insert(&mut self, row: usize, at: usize, column: usize, x: f64) -> Result<(), DcError> {
        if self.created == self.limit {
            return Err(DcError::MatrixTooLarge);
        }
        let entries = &mut self.rows[row].coefficients;
        let members = &mut self.columns[column];
        entries
            .try_reserve(1)
            .map_err(|_| DcError::MatrixTooLarge)?;
        members
            .try_reserve(1)
            .map_err(|_| DcError::MatrixTooLarge)?;
        entries.insert(at, (column, x));
        members.push(row);
        self.created += 1;
        Ok(())
    }

    pub(super) fn eliminate(mut self) -> Result<(Vec<f64>, usize), DcError> {
        let n = self.rows.len();
        for row in &mut self.rows {
            let scale = row
                .coefficients
                .iter()
                .try_fold(0.0_f64, |max, &(_, x)| Ok(max.max(finite(x)?.abs())))?;
            let divisor = if scale == 0.0 { 1.0 } else { scale };
            for (_, x) in &mut row.coefficients {
                *x = finite(*x / divisor)?;
            }
            row.rhs = finite(row.rhs / divisor)?;
        }

        let tolerance = f64::EPSILON * n as f64;
        // Keep coordinates stable in the column index through row swaps.
        let mut order = allocate(n)?;
        let mut positions = allocate(n)?;
        for i in 0..n {
            order[i] = i;
            positions[i] = i;
        }
        for k in 0..n {
            let members = std::mem::take(&mut self.columns[k]);
            let mut best = (0.0, k);
            for &id in &members {
                let pos = positions[id];
                if pos < k {
                    continue;
                }
                let (column, value) = self.rows[id].coefficients[0];
                debug_assert_eq!(column, k);
                let magnitude = value.abs();
                // Match dense partial pivoting: first row in current order on ties.
                if magnitude > best.0 || (magnitude == best.0 && pos < best.1) {
                    best = (magnitude, pos);
                }
            }
            if best.0 <= tolerance {
                return Err(DcError::Singular { column: k });
            }
            order.swap(k, best.1);
            let pivot_id = order[k];
            positions[pivot_id] = k;
            positions[order[best.1]] = best.1;

            let pivot = std::mem::take(&mut self.rows[pivot_id]);
            let diagonal = pivot.coefficients[0].1;
            for id in members {
                if positions[id] <= k {
                    continue;
                }
                let factor = self.rows[id].coefficients.remove(0).1 / diagonal;
                if factor == 0.0 {
                    continue;
                }
                for &(column, value) in &pivot.coefficients[1..] {
                    let entries = &mut self.rows[id].coefficients;
                    match entries.binary_search_by_key(&column, |&(j, _)| j) {
                        Ok(at) => entries[at].1 = finite(entries[at].1 - factor * value)?,
                        Err(at) => {
                            let x = finite(-factor * value)?;
                            if x != 0.0 {
                                self.insert(id, at, column, x)?;
                            }
                        }
                    }
                }
                let rhs = &mut self.rows[id].rhs;
                *rhs = finite(*rhs - factor * pivot.rhs)?;
            }
            self.rows[pivot_id] = pivot;
        }

        let mut x = allocate(n)?;
        for (k, &id) in order.iter().enumerate().rev() {
            let row = &self.rows[id];
            let rhs = row.coefficients[1..]
                .iter()
                .fold(row.rhs, |rhs, &(j, a)| rhs - a * x[j]);
            x[k] = finite(rhs / row.coefficients[0].1)?;
        }
        Ok((x, self.created))
    }

    /// Experimental pre-pivot assembly pattern. No pivot or fill is cached.
    #[cfg(test)]
    pub(super) fn clear_values(&mut self) {
        for row in &mut self.rows {
            for (_, x) in &mut row.coefficients {
                *x = 0.0;
            }
            row.rhs = 0.0;
        }
    }
}

impl Matrix for Sparse {
    fn new(n: usize) -> Result<Self, DcError> {
        if n > MAX_UNKNOWNS {
            return Err(DcError::MatrixTooLarge);
        }
        Ok(Self {
            rows: allocate(n)?,
            columns: allocate(n)?,
            created: 0,
            limit: MAX_COORDINATES,
        })
    }

    fn add(&mut self, row: usize, column: usize, x: f64) -> Result<(), DcError> {
        if column == self.rows.len() {
            self.rows[row].rhs += x;
            return Ok(());
        }
        let entries = &mut self.rows[row].coefficients;
        match entries.binary_search_by_key(&column, |&(j, _)| j) {
            Ok(at) => entries[at].1 += x,
            Err(at) => self.insert(row, at, column, x)?,
        }
        Ok(())
    }

    fn solve(self) -> Result<Vec<f64>, DcError> {
        self.eliminate().map(|(x, _)| x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_dimension_stamp_and_fill() {
        assert!(matches!(
            Sparse::new(MAX_UNKNOWNS + 1),
            Err(DcError::MatrixTooLarge)
        ));
        let mut m = Sparse::new(3).unwrap();
        m.limit = 7;
        // Eliminating the grounded hub creates off-diagonal leaf-to-leaf fill.
        for (i, j, x) in [
            (0, 0, 3.0),
            (1, 1, 1.0),
            (2, 2, 1.0),
            (0, 1, -1.0),
            (1, 0, -1.0),
            (0, 2, -1.0),
            (2, 0, -1.0),
        ] {
            m.add(i, j, x).unwrap();
        }
        assert_eq!(m.add(1, 2, 1.0), Err(DcError::MatrixTooLarge));
        let mut unlimited = m.clone();
        unlimited.limit = MAX_COORDINATES;
        let (x, created) = unlimited.eliminate().unwrap();
        assert_eq!(x, vec![0.0; 3]);
        assert!(created > m.limit);
        assert_eq!(m.solve(), Err(DcError::MatrixTooLarge));
    }
}
