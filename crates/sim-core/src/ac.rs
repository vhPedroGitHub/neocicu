//! Small-signal sinusoidal analysis for linear R/C/L networks.
//!
//! Sources and responses are peak phasors. This solver accepts strictly
//! positive frequencies, avoiding an implicit DC interpretation of reactive
//! elements. Nonlinear devices require an operating-point linearization and
//! are not silently approximated here.

use std::f64::consts::TAU;
use thiserror::Error;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const ZERO: Self = Self { re: 0.0, im: 0.0 };
    pub const ONE: Self = Self { re: 1.0, im: 0.0 };
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    pub fn magnitude(self) -> f64 {
        self.re.hypot(self.im)
    }
    pub fn phase_rad(self) -> f64 {
        self.im.atan2(self.re)
    }
    fn finite(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }
}

impl std::ops::Add for Complex {
    type Output = Self;
    fn add(self, r: Self) -> Self {
        Self::new(self.re + r.re, self.im + r.im)
    }
}
impl std::ops::Sub for Complex {
    type Output = Self;
    fn sub(self, r: Self) -> Self {
        Self::new(self.re - r.re, self.im - r.im)
    }
}
impl std::ops::Mul for Complex {
    type Output = Self;
    fn mul(self, r: Self) -> Self {
        Self::new(
            self.re * r.re - self.im * r.im,
            self.re * r.im + self.im * r.re,
        )
    }
}
impl std::ops::Div for Complex {
    type Output = Self;
    fn div(self, r: Self) -> Self {
        let d = r.re * r.re + r.im * r.im;
        Self::new(
            (self.re * r.re + self.im * r.im) / d,
            (self.im * r.re - self.re * r.im) / d,
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Element {
    Resistor { a: usize, b: usize, ohms: f64 },
    Capacitor { a: usize, b: usize, farads: f64 },
    Inductor { a: usize, b: usize, henries: f64 },
    CurrentSource { a: usize, b: usize, amps: Complex },
    VoltageSource { a: usize, b: usize, volts: Complex },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sweep {
    pub start_hz: f64,
    pub stop_hz: f64,
    pub points: usize,
    pub scale: SweepScale,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SweepScale {
    Linear,
    Logarithmic,
}
#[derive(Clone, Debug, PartialEq)]
pub struct PointResult {
    pub frequency_hz: f64,
    pub node_volts: Vec<Complex>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodePoint {
    pub frequency_hz: f64,
    pub magnitude_db: f64,
    pub phase_rad: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StabilityMargins {
    pub gain_margin_db: Option<f64>,
    pub phase_margin_deg: Option<f64>,
    pub gain_crossover_hz: Option<f64>,
    pub phase_crossover_hz: Option<f64>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum Error {
    #[error("invalid network dimensions, frequency, sweep, or element value")]
    InvalidInput,
    #[error("AC matrix is singular or numerically non-finite")]
    Singular,
}

/// Solve one frequency. Node zero is ground; node voltage zero is returned as 0.
pub fn solve(
    node_count: usize,
    elements: &[Element],
    frequency_hz: f64,
) -> Result<PointResult, Error> {
    if !(2..=256).contains(&node_count)
        || elements.is_empty()
        || !frequency_hz.is_finite()
        || frequency_hz <= 0.0
    {
        return Err(Error::InvalidInput);
    }
    let source_count = elements
        .iter()
        .filter(|e| matches!(e, Element::VoltageSource { .. }))
        .count();
    let size = node_count - 1 + source_count;
    let mut a = vec![vec![Complex::ZERO; size]; size];
    let mut z = vec![Complex::ZERO; size];
    let mut source_index = node_count - 1;
    let omega = TAU * frequency_hz;
    for element in elements {
        let (p, n) = terminals(element);
        if p == n || p >= node_count || n >= node_count {
            return Err(Error::InvalidInput);
        }
        match *element {
            Element::Resistor { ohms, .. } => {
                if !ohms.is_finite() || ohms <= 0.0 {
                    return Err(Error::InvalidInput);
                }
                stamp_admittance(&mut a, p, n, Complex::new(1.0 / ohms, 0.0));
            }
            Element::Capacitor { farads, .. } => {
                if !farads.is_finite() || farads <= 0.0 {
                    return Err(Error::InvalidInput);
                }
                stamp_admittance(&mut a, p, n, Complex::new(0.0, omega * farads));
            }
            Element::Inductor { henries, .. } => {
                if !henries.is_finite() || henries <= 0.0 {
                    return Err(Error::InvalidInput);
                }
                let x = omega * henries;
                stamp_admittance(&mut a, p, n, Complex::new(0.0, -1.0 / x));
            }
            Element::CurrentSource { amps, .. } => {
                if !amps.finite() {
                    return Err(Error::InvalidInput);
                }
                stamp_rhs(&mut z, node_count, p, n, amps);
            }
            Element::VoltageSource { volts, .. } => {
                if !volts.finite() {
                    return Err(Error::InvalidInput);
                }
                let k = source_index;
                source_index += 1;
                stamp_voltage_source(&mut a, &mut z, node_count, p, n, k, volts);
            }
        }
    }
    let solution = gaussian(a, z)?;
    let mut node_volts = vec![Complex::ZERO; node_count];
    node_volts[1..node_count].copy_from_slice(&solution[..node_count - 1]);
    Ok(PointResult {
        frequency_hz,
        node_volts,
    })
}

pub fn sweep(
    node_count: usize,
    elements: &[Element],
    sweep: Sweep,
) -> Result<Vec<PointResult>, Error> {
    if !sweep.start_hz.is_finite()
        || !sweep.stop_hz.is_finite()
        || sweep.start_hz <= 0.0
        || sweep.stop_hz < sweep.start_hz
        || !(2..=100_000).contains(&sweep.points)
    {
        return Err(Error::InvalidInput);
    }
    if sweep.scale == SweepScale::Logarithmic && sweep.start_hz == sweep.stop_hz {
        return Err(Error::InvalidInput);
    }
    (0..sweep.points)
        .map(|i| {
            let fraction = i as f64 / (sweep.points - 1) as f64;
            let f = match sweep.scale {
                SweepScale::Linear => sweep.start_hz + (sweep.stop_hz - sweep.start_hz) * fraction,
                SweepScale::Logarithmic => {
                    sweep.start_hz * (sweep.stop_hz / sweep.start_hz).powf(fraction)
                }
            };
            solve(node_count, elements, f)
        })
        .collect()
}

pub fn bode(
    points: &[PointResult],
    output_positive: usize,
    output_negative: usize,
    input_positive: usize,
    input_negative: usize,
) -> Result<Vec<BodePoint>, Error> {
    if points.is_empty() {
        return Err(Error::InvalidInput);
    }
    points
        .iter()
        .map(|point| {
            if [
                output_positive,
                output_negative,
                input_positive,
                input_negative,
            ]
            .iter()
            .any(|index| *index >= point.node_volts.len())
            {
                return Err(Error::InvalidInput);
            }
            let output = point.node_volts[output_positive] - point.node_volts[output_negative];
            let input = point.node_volts[input_positive] - point.node_volts[input_negative];
            if input.magnitude() == 0.0 {
                return Err(Error::InvalidInput);
            }
            let response = output / input;
            let magnitude = response.magnitude();
            let magnitude_db = if magnitude == 0.0 {
                f64::NEG_INFINITY
            } else {
                20.0 * magnitude.log10()
            };
            Ok(BodePoint {
                frequency_hz: point.frequency_hz,
                magnitude_db,
                phase_rad: response.phase_rad(),
            })
        })
        .collect()
}

/// Estimate classical open-loop stability margins from a Bode response.
/// Crossover values are interpolated in log-frequency; phase is unwrapped
/// before locating -180 degree crossings. Missing crossings are represented
/// as `None` instead of inventing an infinite margin.
pub fn stability_margins(response: &[BodePoint]) -> Result<StabilityMargins, Error> {
    if response.is_empty()
        || response.iter().any(|p| {
            !p.frequency_hz.is_finite()
                || p.frequency_hz <= 0.0
                || !p.magnitude_db.is_finite()
                || !p.phase_rad.is_finite()
        })
        || response
            .windows(2)
            .any(|w| w[0].frequency_hz >= w[1].frequency_hz)
    {
        return Err(Error::InvalidInput);
    }
    let mut phase_deg: Vec<f64> = Vec::with_capacity(response.len());
    for point in response {
        let current = point.phase_rad.to_degrees();
        let unwrapped = if let Some(previous) = phase_deg.last().copied() {
            let mut value: f64 = current;
            while value - previous > 180.0 {
                value -= 360.0;
            }
            while value - previous < -180.0 {
                value += 360.0;
            }
            value
        } else {
            current
        };
        phase_deg.push(unwrapped);
    }
    let mut gain_cross = None;
    let mut phase_margin = None;
    let mut phase_cross = None;
    let mut gain_margin = None;
    for (i, pair) in response.windows(2).enumerate() {
        let [a, b] = [pair[0], pair[1]];
        if gain_cross.is_none() && crosses(a.magnitude_db, b.magnitude_db, 0.0) {
            let f = interpolate_log_frequency(
                a.frequency_hz,
                b.frequency_hz,
                a.magnitude_db,
                b.magnitude_db,
                0.0,
            )?;
            let phase = lerp(
                phase_deg[i],
                phase_deg[i + 1],
                a.magnitude_db,
                b.magnitude_db,
                0.0,
            );
            gain_cross = Some(f);
            phase_margin = Some(180.0 + phase);
        }
        let low = phase_deg[i].min(phase_deg[i + 1]);
        let high = phase_deg[i].max(phase_deg[i + 1]);
        let target = -180.0 + 360.0 * ((low + 180.0) / 360.0).ceil();
        if phase_cross.is_none()
            && target >= low
            && target <= high
            && phase_deg[i] != phase_deg[i + 1]
        {
            let f = interpolate_log_frequency(
                a.frequency_hz,
                b.frequency_hz,
                phase_deg[i],
                phase_deg[i + 1],
                target,
            )?;
            phase_cross = Some(f);
            gain_margin = Some(-lerp(
                a.magnitude_db,
                b.magnitude_db,
                phase_deg[i],
                phase_deg[i + 1],
                target,
            ));
        }
    }
    Ok(StabilityMargins {
        gain_margin_db: gain_margin,
        phase_margin_deg: phase_margin,
        gain_crossover_hz: gain_cross,
        phase_crossover_hz: phase_cross,
    })
}

fn crosses(a: f64, b: f64, target: f64) -> bool {
    (a <= target && b >= target) || (a >= target && b <= target)
}

fn lerp(y0: f64, y1: f64, x0: f64, x1: f64, x: f64) -> f64 {
    if x0 == x1 {
        y0
    } else {
        y0 + (y1 - y0) * ((x - x0) / (x1 - x0))
    }
}

fn interpolate_log_frequency(f0: f64, f1: f64, x0: f64, x1: f64, x: f64) -> Result<f64, Error> {
    if x0 == x1 || ![f0, f1, x0, x1, x].iter().all(|v| v.is_finite()) {
        return Err(Error::InvalidInput);
    }
    let ratio = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
    Ok((f0.ln() + ratio * (f1.ln() - f0.ln())).exp())
}

fn terminals(element: &Element) -> (usize, usize) {
    match *element {
        Element::Resistor { a, b, .. }
        | Element::Capacitor { a, b, .. }
        | Element::Inductor { a, b, .. }
        | Element::CurrentSource { a, b, .. }
        | Element::VoltageSource { a, b, .. } => (a, b),
    }
}
fn stamp_admittance(a: &mut [Vec<Complex>], p: usize, n: usize, y: Complex) {
    stamp_node(a, p, p, y);
    stamp_node(a, n, n, y);
    stamp_node(a, p, n, Complex::ZERO - y);
    stamp_node(a, n, p, Complex::ZERO - y);
}
fn stamp_node(a: &mut [Vec<Complex>], row: usize, col: usize, value: Complex) {
    if row != 0 && col != 0 {
        a[row - 1][col - 1] = a[row - 1][col - 1] + value;
    }
}
fn stamp_rhs(z: &mut [Complex], nodes: usize, p: usize, n: usize, current: Complex) {
    if p != 0 {
        z[p - 1] = z[p - 1] - current;
    }
    if n != 0 {
        z[n - 1] = z[n - 1] + current;
    }
    debug_assert!(p < nodes && n < nodes);
}
fn stamp_voltage_source(
    a: &mut [Vec<Complex>],
    z: &mut [Complex],
    nodes: usize,
    p: usize,
    n: usize,
    k: usize,
    voltage: Complex,
) {
    if p != 0 {
        a[p - 1][k] = a[p - 1][k] + Complex::ONE;
        a[k][p - 1] = a[k][p - 1] + Complex::ONE;
    }
    if n != 0 {
        a[n - 1][k] = a[n - 1][k] - Complex::ONE;
        a[k][n - 1] = a[k][n - 1] - Complex::ONE;
    }
    z[k] = voltage;
    debug_assert!(p < nodes && n < nodes);
}
fn gaussian(mut a: Vec<Vec<Complex>>, mut b: Vec<Complex>) -> Result<Vec<Complex>, Error> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&x, &y| a[x][col].magnitude().total_cmp(&a[y][col].magnitude()))
            .ok_or(Error::Singular)?;
        if a[pivot][col].magnitude() <= f64::MIN_POSITIVE {
            return Err(Error::Singular);
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let divisor = a[col][col];
        for value in a[col].iter_mut().skip(col) {
            *value = *value / divisor;
        }
        b[col] = b[col] / divisor;
        let pivot_row = a[col].clone();
        for row in 0..n {
            if row == col {
                continue;
            }
            let factor = a[row][col];
            for (value, pivot_value) in a[row].iter_mut().skip(col).zip(&pivot_row[col..]) {
                *value = *value - factor * *pivot_value;
            }
            b[row] = b[row] - factor * b[col];
        }
    }
    if b.iter().any(|value| !value.finite()) {
        return Err(Error::Singular);
    }
    Ok(b)
}
