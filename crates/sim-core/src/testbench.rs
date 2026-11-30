//! Runtime assertions and measurement checks for caller-driven simulation benches.

#[derive(Clone, Debug, PartialEq)]
pub enum Assertion {
    Within {
        name: String,
        value: f64,
        lower: f64,
        upper: f64,
    },
    GreaterThan {
        name: String,
        value: f64,
        limit: f64,
    },
    LessThan {
        name: String,
        value: f64,
        limit: f64,
    },
    Finite {
        name: String,
        value: f64,
    },
    StableFor {
        name: String,
        samples: Vec<(f64, f64)>,
        start_time: f64,
        duration: f64,
        tolerance: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AssertionResult {
    pub name: String,
    pub passed: bool,
    pub measured: Option<f64>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BenchReport {
    pub assertions: Vec<AssertionResult>,
    pub passed: bool,
    pub failed: usize,
}

pub fn evaluate(assertions: &[Assertion]) -> BenchReport {
    let results: Vec<_> = assertions.iter().map(evaluate_one).collect();
    let failed = results.iter().filter(|result| !result.passed).count();
    BenchReport {
        assertions: results,
        passed: failed == 0,
        failed,
    }
}

fn evaluate_one(assertion: &Assertion) -> AssertionResult {
    let (name, value, valid, passed, description) = match assertion {
        Assertion::Within {
            name,
            value,
            lower,
            upper,
        } => {
            let valid =
                value.is_finite() && lower.is_finite() && upper.is_finite() && lower <= upper;
            (
                name,
                Some(*value),
                valid,
                valid && *value >= *lower && *value <= *upper,
                "within requested bounds",
            )
        }
        Assertion::GreaterThan { name, value, limit } => {
            let valid = value.is_finite() && limit.is_finite();
            (
                name,
                Some(*value),
                valid,
                valid && *value > *limit,
                "greater than limit",
            )
        }
        Assertion::LessThan { name, value, limit } => {
            let valid = value.is_finite() && limit.is_finite();
            (
                name,
                Some(*value),
                valid,
                valid && *value < *limit,
                "less than limit",
            )
        }
        Assertion::Finite { name, value } => {
            (name, Some(*value), true, value.is_finite(), "finite value")
        }
        Assertion::StableFor {
            name,
            samples,
            start_time,
            duration,
            tolerance,
        } => {
            let valid = start_time.is_finite()
                && duration.is_finite()
                && *duration > 0.0
                && tolerance.is_finite()
                && *tolerance >= 0.0
                && samples
                    .iter()
                    .all(|(time, value)| time.is_finite() && value.is_finite())
                && samples.windows(2).all(|pair| pair[0].0 < pair[1].0);
            let end_time = *start_time + *duration;
            let window: Vec<_> = samples
                .iter()
                .filter(|(time, _)| *time >= *start_time && *time <= end_time)
                .map(|(_, value)| *value)
                .collect();
            let stable = valid
                && !window.is_empty()
                && window
                    .iter()
                    .all(|value| (*value - window[0]).abs() <= *tolerance);
            (
                name,
                window.last().copied(),
                valid,
                stable,
                "stable throughout requested interval",
            )
        }
    };
    let message = if !valid {
        "invalid assertion input"
    } else if passed {
        description
    } else {
        "assertion failed"
    };
    AssertionResult {
        name: name.clone(),
        passed,
        measured: value,
        message: message.to_owned(),
    }
}
