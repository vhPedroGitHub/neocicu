//! Safe arithmetic for engineering quantities and named parameters.
//!
//! Literals are decimal/scientific numbers, optionally followed by an SI prefix:
//! `p`, `n`, `u`, `µ`, `m`, `k`, `M`, `G`, `T`. `4k7` is RKM
//! notation for `4.7k`; `R` is the RKM decimal marker without scaling.
//! Prefixes are case-sensitive (`m` is milli, `M` mega), not SPICE's
//! case-insensitive suffixes. Literals are dimensionless; assign a unit via
//! [`Quantity::new`] or refer to a typed [`Parameter`](crate::Parameter).
//! Thus `1m` is milli, never one meter; there are no unit suffixes or implicit
//! multiplication. Names use ASCII letters/underscore followed by ASCII
//! alphanumerics/underscore. Expressions use `+ - * /`, unary signs and
//! parentheses, with conventional precedence. Definitions can refer forward
//! to other definitions; cycles and unknown names are errors.
//!
//! Values are in SI base units. Percent and degree are converted to fractions
//! and radians. Celsius is rejected because affine temperatures cannot safely
//! participate in ordinary arithmetic. Custom units are opaque dimensions.
//! No functions, implicit unit conversion syntax, or executable code is accepted.

use std::collections::BTreeMap;

use crate::{Parameter, Unit};

/// Dimension exponents, including opaque dimensions for custom units.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Dimension(BTreeMap<String, i32>);

/// An SI-normalized numeric value and its dimension.
#[derive(Debug, Clone, PartialEq)]
pub struct Quantity {
    pub value: f64,
    pub dimension: Dimension,
}

/// Structured parse and evaluation errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Syntax { position: usize },
    UnknownParameter(String),
    CyclicParameter(String),
    DuplicateParameter(String),
    NonNumericParameter(String),
    UnsupportedUnit(String),
    DimensionMismatch,
    DivisionByZero,
    NonFinite,
    ComplexityLimit,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Error {}

impl Quantity {
    /// Construct a quantity from a value expressed in the given T-110 unit.
    pub fn new(value: f64, unit: &Unit) -> Result<Self, Error> {
        let (scale, axes): (f64, Vec<(&str, i32)>) = match unit {
            Unit::Dimensionless => (1., vec![]),
            Unit::Percent => (0.01, vec![]),
            Unit::Ohm => (1., vec![("kg", 1), ("m", 2), ("s", -3), ("A", -2)]),
            Unit::Siemens => (1., vec![("kg", -1), ("m", -2), ("s", 3), ("A", 2)]),
            Unit::Farad => (1., vec![("kg", -1), ("m", -2), ("s", 4), ("A", 2)]),
            Unit::Henry => (1., vec![("kg", 1), ("m", 2), ("s", -2), ("A", -2)]),
            Unit::Volt => (1., vec![("kg", 1), ("m", 2), ("s", -3), ("A", -1)]),
            Unit::Ampere => (1., vec![("A", 1)]),
            Unit::Coulomb => (1., vec![("A", 1), ("s", 1)]),
            Unit::Watt => (1., vec![("kg", 1), ("m", 2), ("s", -3)]),
            Unit::Joule => (1., vec![("kg", 1), ("m", 2), ("s", -2)]),
            Unit::Second => (1., vec![("s", 1)]),
            Unit::Hertz => (1., vec![("s", -1)]),
            Unit::Kelvin => (1., vec![("K", 1)]),
            Unit::Meter => (1., vec![("m", 1)]),
            Unit::Kilogram => (1., vec![("kg", 1)]),
            Unit::Radian => (1., vec![]),
            Unit::Degree => (std::f64::consts::PI / 180., vec![]),
            Unit::Celsius => return Err(Error::UnsupportedUnit("Celsius".into())),
            Unit::Custom(name) if !name.trim().is_empty() => {
                let value = finite(value)?;
                return Ok(Self {
                    value,
                    dimension: Dimension(BTreeMap::from([(format!("custom:{name}"), 1)])),
                });
            }
            Unit::Custom(name) => return Err(Error::UnsupportedUnit(name.clone())),
        };
        Ok(Self {
            value: finite(value * scale)?,
            dimension: Dimension(axes.into_iter().map(|(k, v)| (k.into(), v)).collect()),
        })
    }

    /// Check that this result is compatible with a requested unit.
    pub fn require_unit(&self, unit: &Unit) -> Result<(), Error> {
        if self.dimension == Self::new(1., unit)?.dimension {
            Ok(())
        } else {
            Err(Error::DimensionMismatch)
        }
    }
}

fn finite(value: f64) -> Result<f64, Error> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::NonFinite)
    }
}

/// An independent parameter environment; definitions are never executed as code.
#[derive(Default)]
pub struct Parameters {
    values: BTreeMap<String, Quantity>,
    definitions: BTreeMap<String, String>,
}

impl Parameters {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a concrete T-110 numeric parameter.
    pub fn insert_parameter(&mut self, parameter: &Parameter) -> Result<(), Error> {
        let value = parameter
            .value
            .as_f64()
            .ok_or_else(|| Error::NonNumericParameter(parameter.name.clone()))?;
        self.insert(&parameter.name, Quantity::new(value, &parameter.unit)?)
    }

    pub fn insert(&mut self, name: &str, value: Quantity) -> Result<(), Error> {
        self.check_name(name)?;
        finite(value.value)?;
        self.values.insert(name.into(), value);
        Ok(())
    }

    /// Add a `.param`-style expression; evaluation and reference resolution are lazy.
    pub fn define(&mut self, name: &str, expression: &str) -> Result<(), Error> {
        self.check_name(name)?;
        self.definitions.insert(name.into(), expression.into());
        Ok(())
    }

    fn check_name(&self, name: &str) -> Result<(), Error> {
        let mut chars = name.bytes();
        if !matches!(chars.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_'))
            || !chars.all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return Err(Error::Syntax { position: 0 });
        }
        if self.values.contains_key(name) || self.definitions.contains_key(name) {
            return Err(Error::DuplicateParameter(name.into()));
        }
        Ok(())
    }

    /// Evaluate an expression with this environment.
    pub fn evaluate(&self, expression: &str) -> Result<Quantity, Error> {
        self.eval(expression, &mut Vec::new(), 0, &mut 65536)
    }

    fn eval(
        &self,
        expression: &str,
        stack: &mut Vec<String>,
        depth: usize,
        budget: &mut usize,
    ) -> Result<Quantity, Error> {
        if depth > 64 || expression.len() > 4096 || *budget < expression.len().max(1) {
            return Err(Error::ComplexityLimit);
        }
        *budget -= expression.len().max(1);
        let mut parser = Parser {
            input: expression,
            pos: 0,
            env: self,
            stack,
            depth,
            budget,
        };
        let result = parser.expression()?;
        parser.space();
        if parser.pos != expression.len() {
            return Err(Error::Syntax {
                position: parser.pos,
            });
        }
        Ok(result)
    }
}

/// Evaluate a standalone dimensionless expression.
pub fn evaluate(expression: &str) -> Result<Quantity, Error> {
    Parameters::new().evaluate(expression)
}

struct Parser<'a, 'b> {
    input: &'a str,
    pos: usize,
    env: &'a Parameters,
    stack: &'b mut Vec<String>,
    depth: usize,
    budget: &'b mut usize,
}

impl Parser<'_, '_> {
    fn space(&mut self) {
        while self
            .input
            .as_bytes()
            .get(self.pos)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.pos += 1;
        }
    }
    fn take(&mut self, c: u8) -> bool {
        self.space();
        if self.input.as_bytes().get(self.pos) == Some(&c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expression(&mut self) -> Result<Quantity, Error> {
        let mut a = self.term()?;
        loop {
            let sign = if self.take(b'+') {
                1.
            } else if self.take(b'-') {
                -1.
            } else {
                break;
            };
            let b = self.term()?;
            if a.dimension != b.dimension {
                return Err(Error::DimensionMismatch);
            }
            a.value = finite(a.value + sign * b.value)?;
        }
        Ok(a)
    }
    fn term(&mut self) -> Result<Quantity, Error> {
        let mut a = self.atom()?;
        loop {
            let divide = if self.take(b'*') {
                false
            } else if self.take(b'/') {
                true
            } else {
                break;
            };
            let b = self.atom()?;
            if divide && b.value == 0. {
                return Err(Error::DivisionByZero);
            }
            a.value = finite(if divide {
                a.value / b.value
            } else {
                a.value * b.value
            })?;
            for (key, exponent) in b.dimension.0 {
                let n = a.dimension.0.entry(key).or_default();
                let exponent = if divide {
                    exponent.checked_neg().ok_or(Error::ComplexityLimit)?
                } else {
                    exponent
                };
                *n = n.checked_add(exponent).ok_or(Error::ComplexityLimit)?;
            }
            a.dimension.0.retain(|_, n| *n != 0);
        }
        Ok(a)
    }
    fn atom(&mut self) -> Result<Quantity, Error> {
        self.space();
        if self.depth >= 64 {
            return Err(Error::ComplexityLimit);
        }
        if self.take(b'+') || self.take(b'-') {
            let negative = self.input.as_bytes()[self.pos - 1] == b'-';
            self.depth += 1;
            let mut q = self.atom()?;
            self.depth -= 1;
            if negative {
                q.value = -q.value;
            }
            return Ok(q);
        }
        if self.take(b'(') {
            self.depth += 1;
            let q = self.expression()?;
            self.depth -= 1;
            if !self.take(b')') {
                return Err(Error::Syntax { position: self.pos });
            }
            return Ok(q);
        }
        self.space();
        let start = self.pos;
        let bytes = self.input.as_bytes();
        if bytes
            .get(start)
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        {
            self.pos += 1;
            while bytes
                .get(self.pos)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
            {
                self.pos += 1;
            }
            let name = &self.input[start..self.pos];
            if let Some(value) = self.env.values.get(name) {
                return Ok(value.clone());
            }
            let definition = self
                .env
                .definitions
                .get(name)
                .ok_or_else(|| Error::UnknownParameter(name.into()))?;
            if self.stack.iter().any(|s| s == name) {
                return Err(Error::CyclicParameter(name.into()));
            }
            self.stack.push(name.into());
            let result = self
                .env
                .eval(definition, self.stack, self.depth + 1, self.budget);
            self.stack.pop();
            return result;
        }
        while bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
            self.pos += 1;
        }
        let mut digits = self.pos > start;
        if bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            let before = self.pos;
            while bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
                self.pos += 1;
            }
            digits |= self.pos > before;
        }
        if !digits {
            return Err(Error::Syntax { position: start });
        }
        if matches!(bytes.get(self.pos), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let before = self.pos;
            while bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
                self.pos += 1;
            }
            if before == self.pos {
                return Err(Error::Syntax { position: self.pos });
            }
        }
        let number_end = self.pos;
        let mut value: f64 = self.input[start..number_end]
            .parse()
            .map_err(|_| Error::Syntax { position: start })?;
        let suffix = self.input[self.pos..].chars().next();
        let scale = match suffix {
            Some('p') => Some(1e-12),
            Some('n') => Some(1e-9),
            Some('u' | 'µ') => Some(1e-6),
            Some('m') => Some(1e-3),
            Some('k') => Some(1e3),
            Some('M') => Some(1e6),
            Some('G') => Some(1e9),
            Some('T') => Some(1e12),
            Some('R') => Some(1.),
            _ => None,
        };
        if let Some(scale) = scale {
            self.pos += suffix.expect("scale has suffix").len_utf8();
            let fraction_start = self.pos;
            while bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
                self.pos += 1;
            }
            if self.pos > fraction_start {
                if self.input[start..number_end].contains(['.', 'e', 'E']) {
                    return Err(Error::Syntax {
                        position: fraction_start,
                    });
                }
                let fraction: f64 = format!("0.{}", &self.input[fraction_start..self.pos])
                    .parse()
                    .map_err(|_| Error::Syntax {
                        position: fraction_start,
                    })?;
                value += fraction;
            }
            value *= scale;
        }
        Quantity::new(value, &Unit::Dimensionless)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_and_precedence() {
        for (text, expected) in [
            ("1k", 1e3),
            ("100n", 100e-9),
            ("4k7", 4700.),
            ("1e-6", 1e-6),
            ("2R2", 2.2),
            ("1M", 1e6),
            ("1µ", 1e-6),
            ("-(2+3)*4", -20.),
        ] {
            let value = evaluate(text).unwrap().value;
            assert!((value - expected).abs() < 1e-12 * expected.abs().max(1.));
        }
    }

    #[test]
    fn parameters_and_dimensions() {
        let mut p = Parameters::new();
        p.insert_parameter(&Parameter::quantity("v", 12., Unit::Volt))
            .unwrap();
        p.insert_parameter(&Parameter::quantity("r", 4., Unit::Ohm))
            .unwrap();
        p.define("i", "v/r").unwrap();
        let i = p.evaluate("i * 2").unwrap();
        assert_eq!(i.value, 6.);
        assert_eq!(i.require_unit(&Unit::Ampere), Ok(()));
        assert_eq!(p.evaluate("v+r"), Err(Error::DimensionMismatch));
        assert_eq!(
            Quantity::new(1., &Unit::Celsius),
            Err(Error::UnsupportedUnit("Celsius".into()))
        );
        assert_eq!(
            Quantity::new(180., &Unit::Degree).unwrap().value,
            std::f64::consts::PI
        );
    }

    #[test]
    fn errors_are_structured() {
        let mut p = Parameters::new();
        p.define("a", "b").unwrap();
        p.define("b", "a").unwrap();
        assert!(matches!(p.evaluate("a"), Err(Error::CyclicParameter(_))));
        assert!(matches!(
            p.evaluate("missing"),
            Err(Error::UnknownParameter(_))
        ));
        assert_eq!(p.evaluate("1/0"), Err(Error::DivisionByZero));
        assert_eq!(p.evaluate("1e999"), Err(Error::NonFinite));
        for bad in ["", "1e", "1.2k3", "1kfoo", "(1", "1 2", "1**2"] {
            assert!(p.evaluate(bad).is_err(), "{bad}");
        }
    }
}
