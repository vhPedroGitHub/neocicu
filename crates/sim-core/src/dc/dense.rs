//! Dense row-major baseline kept for correctness cross-checks and benchmarks.
//!
//! This is the original augmented-matrix elimination. It is not the default
//! DC backend; [`super::Backend::Dense`] selects it explicitly so tests and
//! benchmarks can compare sparse results against an independent implementation.

use super::{finite, DcError, Matrix};

pub(super) struct Dense {
    width: usize,
    data: Vec<f64>,
}

impl Matrix for Dense {
    fn new(n: usize) -> Result<Self, DcError> {
        let width = n.checked_add(1).ok_or(DcError::MatrixTooLarge)?;
        let size = n.checked_mul(width).ok_or(DcError::MatrixTooLarge)?;
        let mut data = Vec::new();
        data.try_reserve_exact(size)
            .map_err(|_| DcError::MatrixTooLarge)?;
        data.resize(size, 0.0);
        Ok(Self { width, data })
    }

    fn add(&mut self, row: usize, column: usize, x: f64) -> Result<(), DcError> {
        self.data[row * self.width + column] = finite(self.data[row * self.width + column] + x)?;
        Ok(())
    }

    fn solve(mut self) -> Result<Vec<f64>, DcError> {
        let w = self.width;
        let n = w - 1;
        // Normalize by each row's largest coefficient (not the RHS). An
        // all-zero row needs no scaling and will eventually cause a zero pivot.
        for row in self.data.chunks_exact_mut(w) {
            let scale = row[..n]
                .iter()
                .try_fold(0.0_f64, |max, &x| Ok(max.max(finite(x)?.abs())))?;
            let divisor = if scale == 0.0 { 1.0 } else { scale };
            for x in row {
                *x = finite(*x / divisor)?;
            }
        }
        let tolerance = f64::EPSILON * n as f64;
        for k in 0..n {
            let mut pivot = k;
            for row in k + 1..n {
                // Strict comparison keeps the first row on ties.
                if self.data[row * w + k].abs() > self.data[pivot * w + k].abs() {
                    pivot = row;
                }
            }
            if self.data[pivot * w + k].abs() <= tolerance {
                return Err(DcError::Singular { column: k });
            }
            if pivot != k {
                for j in k..w {
                    self.data.swap(k * w + j, pivot * w + j);
                }
            }
            let (upper, lower) = self.data.split_at_mut((k + 1) * w);
            let pivot_row = &upper[k * w..];
            for row in lower.chunks_exact_mut(w) {
                let factor = finite(row[k] / pivot_row[k])?;
                row[k] = 0.0;
                if factor != 0.0 {
                    for (x, y) in row[k + 1..].iter_mut().zip(&pivot_row[k + 1..]) {
                        *x = finite(*x - factor * y)?;
                    }
                }
            }
        }
        let mut x = vec![0.0; n];
        for k in (0..n).rev() {
            let row = &self.data[k * w..(k + 1) * w];
            let rhs = row[k + 1..n]
                .iter()
                .zip(&x[k + 1..])
                .fold(row[n], |rhs, (a, b)| rhs - a * b);
            x[k] = finite(rhs / row[k])?;
        }
        Ok(x)
    }
}
