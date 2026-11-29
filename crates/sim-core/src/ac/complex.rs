use std::ops::{Add, Div, Mul, Sub};

use crate::dc::{sparse::Scalar, DcError};

/// A rectangular complex phasor.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub fn norm(self) -> f64 {
        self.re.hypot(self.im)
    }

    pub(crate) fn is_finite(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }

    pub(crate) fn scale(self, factor: f64) -> Self {
        Self::new(self.re * factor, self.im * factor)
    }
}

impl Add for Complex {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self::new(self.re + rhs.re, self.im + rhs.im)
    }
}

impl Sub for Complex {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self::new(self.re - rhs.re, self.im - rhs.im)
    }
}

impl Mul for Complex {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        Self::new(
            self.re * rhs.re - self.im * rhs.im,
            self.re * rhs.im + self.im * rhs.re,
        )
    }
}

impl Div for Complex {
    type Output = Self;

    fn div(self, rhs: Self) -> Self {
        // Normalize before forming the squared magnitude so even a very
        // large or small pivot can be used without squaring it directly.
        let scale = rhs.re.abs().max(rhs.im.abs());
        let re = rhs.re / scale;
        let im = rhs.im / scale;
        let norm_squared = re * re + im * im;
        let scaled = Self::new(self.re / scale, self.im / scale);
        scaled * Self::new(re / norm_squared, -im / norm_squared)
    }
}

impl Scalar for Complex {
    fn magnitude(self) -> f64 {
        self.norm()
    }

    fn checked(self) -> Result<Self, DcError> {
        if self.is_finite() {
            Ok(self)
        } else {
            Err(DcError::NonFiniteArithmetic)
        }
    }
}
