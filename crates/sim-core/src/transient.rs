//! Deterministic linear R/C/L transient slice using backward Euler and step doubling.
//!
//! The caller supplies a fully bound network and either a source callback or
//! waveform descriptors via [`sources`]. Ground is node 0. At `start`, capacitor voltage
//! and inductor current ICs are hard MNA constraints solved jointly with KCL and ideal
//! voltage sources. Inconsistent or non-unique constrained systems fail explicitly.
//! Ideal impulses are not modeled. Source values are sampled at every step's right
//! endpoint; at a declared breakpoint the value is right-continuous (post-event).
//! Duplicate-time PWL knots must be collapsed by the caller to the final value (last
//! duplicate wins). Each declared breakpoint is landed on exactly once.
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

pub mod sources;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Node(pub usize);
pub type ElementId = usize;

/// Integration formulas available to companion-model clients. The built-in
/// [`solve`] routine currently uses backward Euler; this enum lets device and
/// nonlinear backends share validated coefficients without silently changing
/// that solver's numerical behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegrationMethod {
    BackwardEuler,
    Trapezoidal,
    Gear2,
}

/// Coefficients for `dx/dt = a0*x[n] + history` at the new sample.
/// Gear2 uses the constant-step BDF2 formula and requires two previous states.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntegrationCoefficients {
    pub current: f64,
    pub previous: f64,
    pub previous2: f64,
}

/// Return differentiation coefficients for a positive finite time step.
pub fn integration_coefficients(
    method: IntegrationMethod,
    step_seconds: f64,
) -> Option<IntegrationCoefficients> {
    if !step_seconds.is_finite() || step_seconds <= 0.0 {
        return None;
    }
    let inv = step_seconds.recip();
    Some(match method {
        IntegrationMethod::BackwardEuler => IntegrationCoefficients {
            current: inv,
            previous: -inv,
            previous2: 0.0,
        },
        IntegrationMethod::Trapezoidal => IntegrationCoefficients {
            current: 2.0 * inv,
            previous: -2.0 * inv,
            previous2: 0.0,
        },
        IntegrationMethod::Gear2 => IntegrationCoefficients {
            current: 1.5 * inv,
            previous: -2.0 * inv,
            previous2: 0.5 * inv,
        },
    })
}

/// A localized threshold crossing between two accepted transient samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EventCrossing {
    pub time_seconds: f64,
    pub value: f64,
    pub rising: bool,
}

/// Linearly localize a threshold crossing in a continuous scalar observable.
/// Exact endpoint hits are reported once; flat segments cannot create events.
pub fn detect_threshold_crossing(
    t0: f64,
    y0: f64,
    t1: f64,
    y1: f64,
    threshold: f64,
) -> Option<EventCrossing> {
    if ![t0, y0, t1, y1, threshold].iter().all(|x| x.is_finite()) || t1 <= t0 {
        return None;
    }
    let d0 = y0 - threshold;
    let d1 = y1 - threshold;
    if d0 == 0.0 || d1 == 0.0 || d0.is_sign_positive() == d1.is_sign_positive() {
        return None;
    }
    let fraction = -d0 / (d1 - d0);
    if !(0.0..=1.0).contains(&fraction) {
        return None;
    }
    Some(EventCrossing {
        time_seconds: t0 + fraction * (t1 - t0),
        value: threshold,
        rising: y1 > y0,
    })
}

/// Estimate an explicit stability ceiling for a linear passive RC network.
/// Returns `None` for invalid data or when the network has no finite RC pole.
/// Implicit methods do not need this bound; it is useful to cap explicit
/// companion models coupled to this solver.
pub fn rc_stability_step(elements: &[Element]) -> Option<f64> {
    let mut fastest_rate = 0.0_f64;
    for capacitor in elements {
        let Element::Capacitor { id, a, b, farads } = *capacitor else {
            continue;
        };
        if !farads.is_finite() || farads <= 0.0 {
            return None;
        }
        let conductance: f64 = elements
            .iter()
            .filter_map(|element| {
                if let Element::Resistor {
                    a: p, b: q, ohms, ..
                } = *element
                {
                    if !ohms.is_finite() || ohms <= 0.0 {
                        return Some(f64::NAN);
                    }
                    let attached = (p == a && q == b)
                        || (p == b && q == a)
                        || ((p == a || p == b) && (q.0 == 0 || q == a || q == b))
                        || ((q == a || q == b) && (p.0 == 0 || p == a || p == b));
                    attached.then_some(ohms.recip())
                } else {
                    None
                }
            })
            .sum();
        if !conductance.is_finite() {
            return None;
        }
        if conductance > 0.0 {
            fastest_rate = fastest_rate.max(conductance / farads);
        }
        let _ = id;
    }
    (fastest_rate > 0.0).then_some(0.5 / fastest_rate)
}
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    Resistor {
        id: ElementId,
        a: Node,
        b: Node,
        ohms: f64,
    },
    Capacitor {
        id: ElementId,
        a: Node,
        b: Node,
        farads: f64,
    },
    Inductor {
        id: ElementId,
        a: Node,
        b: Node,
        henries: f64,
    },
    CurrentSource {
        id: ElementId,
        a: Node,
        b: Node,
    },
    VoltageSource {
        id: ElementId,
        a: Node,
        b: Node,
    },
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InitialConditions {
    /// Required entry for every capacitor; voltage is `V(a)-V(b)`.
    pub capacitor_volts: BTreeMap<ElementId, f64>,
    /// Required entry for every inductor; current flows from `a` to `b`.
    pub inductor_amps: BTreeMap<ElementId, f64>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// Initial integration step in seconds.
    pub initial_step: f64,
    /// Minimum step in seconds.
    pub min_step: f64,
    /// Maximum step in seconds.
    pub max_step: f64,
    /// Absolute error tolerance for node and capacitor voltages (V).
    pub abs_tol: f64,
    /// Absolute local-error tolerance for inductor current state variables (A).
    pub abs_current_tol: f64,
    /// Dimensionless relative error tolerance shared by all state variables.
    pub rel_tol: f64,
    /// Maximum attempted steps.
    pub max_steps: usize,
    /// Maximum consecutive rejected steps.
    pub max_rejections: usize,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub time: f64,
    pub node_volts: Vec<f64>,
    /// Capacitor state, keyed by element ID; voltage is `V(a)-V(b)`.
    pub capacitor_volts: BTreeMap<ElementId, f64>,
    /// Inductor state, keyed by element ID; current flows from `a` to `b`.
    pub inductor_amps: BTreeMap<ElementId, f64>,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Work {
    pub attempted_steps: usize,
    pub accepted_steps: usize,
    pub rejected_steps: usize,
    pub linear_solves: usize,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub samples: Vec<Sample>,
    pub work: Work,
}
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum Error {
    #[error("invalid network, IC map, time, source, or integration limit")]
    InvalidInput,
    #[error("initial IC/source constraints are inconsistent")]
    InitialInconsistent,
    #[error("initial IC/source constraints are not uniquely solvable")]
    InitialNonUnique,
    #[error("transient matrix is singular, ill-conditioned, or non-finite")]
    Singular,
    #[error("step or rejection budget exhausted")]
    BudgetExceeded,
}

/// Integrate to `stop`, returning the initial state and every accepted endpoint.
/// `source(id,t)` returns amperes for a current source and volts for a voltage source.
#[allow(clippy::too_many_arguments)]
pub fn solve(
    node_count: usize,
    elements: &[Element],
    initial: &InitialConditions,
    source: &dyn Fn(ElementId, f64) -> f64,
    breakpoints: &[f64],
    start: f64,
    stop: f64,
    o: Options,
) -> Result<Report, Error> {
    if !(2..=256).contains(&node_count)
        || elements.len() > 512
        || elements.is_empty()
        || !start.is_finite()
        || !stop.is_finite()
        || stop <= start
        || !valid_options(o)
    {
        return Err(Error::InvalidInput);
    }
    let mut ids = BTreeSet::new();
    for e in elements {
        let (id, a, b, val) = match *e {
            Element::Resistor { id, a, b, ohms } => (id, a, b, ohms),
            Element::Capacitor { id, a, b, farads } => (id, a, b, farads),
            Element::Inductor { id, a, b, henries } => (id, a, b, henries),
            Element::CurrentSource { id, a, b } | Element::VoltageSource { id, a, b } => {
                (id, a, b, 1.0)
            }
        };
        if !ids.insert(id)
            || a == b
            || a.0 >= node_count
            || b.0 >= node_count
            || !val.is_finite()
            || val <= 0.0
        {
            return Err(Error::InvalidInput);
        }
    }
    let caps: Vec<_> = elements
        .iter()
        .filter_map(|e| {
            if let Element::Capacitor { id, .. } = e {
                Some(*id)
            } else {
                None
            }
        })
        .collect();
    let inds: Vec<_> = elements
        .iter()
        .filter_map(|e| {
            if let Element::Inductor { id, .. } = e {
                Some(*id)
            } else {
                None
            }
        })
        .collect();
    if initial.capacitor_volts.len() != caps.len()
        || initial.inductor_amps.len() != inds.len()
        || caps
            .iter()
            .any(|id| !initial.capacitor_volts.contains_key(id))
        || inds
            .iter()
            .any(|id| !initial.inductor_amps.contains_key(id))
        || initial
            .capacitor_volts
            .values()
            .chain(initial.inductor_amps.values())
            .any(|x| !x.is_finite())
    {
        return Err(Error::InvalidInput);
    }
    if breakpoints
        .iter()
        .any(|t| !t.is_finite() || *t <= start || *t >= stop)
        || breakpoints.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(Error::InvalidInput);
    }
    let (mut v, mut capv, mut indi) = initial_state(node_count, elements, initial, start, source)?;
    let mut samples = vec![Sample {
        time: start,
        node_volts: v.clone(),
        capacitor_volts: capv.clone(),
        inductor_amps: indi.clone(),
    }];
    let mut work = Work {
        linear_solves: 1,
        ..Work::default()
    };
    let mut times = breakpoints.to_vec();
    times.push(stop);
    let mut event = 0;
    let mut t = start;
    let mut h = o.initial_step.min(o.max_step);
    let mut rejects = 0;
    while t < stop {
        if work.attempted_steps >= o.max_steps {
            return Err(Error::BudgetExceeded);
        }
        while times[event] <= t {
            event += 1
        }
        let target = times[event];
        let remaining = target - t;
        h = h.min(remaining);
        let end = if h == remaining {
            target
        } else {
            (t + h).min(target)
        };
        if h < o.min_step && target - t > o.min_step * (1.0 + 1e-12) {
            return Err(Error::BudgetExceeded);
        }
        work.attempted_steps += 1;
        let coarse = advance(node_count, elements, &capv, &indi, h, end, source);
        work.linear_solves += 1;
        let half = advance(
            node_count,
            elements,
            &capv,
            &indi,
            h * 0.5,
            t + h * 0.5,
            source,
        );
        work.linear_solves += 1;
        let fine = match half {
            Ok((_, cm, im)) => {
                let r = advance(node_count, elements, &cm, &im, h * 0.5, end, source);
                work.linear_solves += 1;
                r
            }
            Err(e) => Err(e),
        };
        let ((vc, cc, ci), (vf, cf, ifine)) = match (coarse, fine) {
            (Ok(a), Ok(b)) => (a, b),
            _ => {
                work.rejected_steps += 1;
                rejects += 1;
                if rejects > o.max_rejections || h <= o.min_step {
                    return Err(Error::Singular);
                }
                h = (h * 0.5).max(o.min_step);
                continue;
            }
        };
        let node_error = vc
            .iter()
            .zip(&vf)
            .map(|(a, b)| (a - b).abs() / (o.abs_tol + o.rel_tol * a.abs().max(b.abs())))
            .fold(0.0_f64, f64::max);
        let cap_error = cc
            .iter()
            .map(|(id, a)| {
                let b = cf[id];
                (a - b).abs() / (o.abs_tol + o.rel_tol * a.abs().max(b.abs()))
            })
            .fold(0.0_f64, f64::max);
        let inductor_error = ci
            .iter()
            .map(|(id, a)| {
                let b = ifine[id];
                (a - b).abs() / (o.abs_current_tol + o.rel_tol * a.abs().max(b.abs()))
            })
            .fold(0.0_f64, f64::max);
        let err = node_error.max(cap_error).max(inductor_error);
        if err > 1.0 {
            work.rejected_steps += 1;
            rejects += 1;
            if rejects > o.max_rejections || h <= o.min_step {
                return Err(Error::BudgetExceeded);
            }
            h = (h * 0.8 / err.sqrt()).max(o.min_step);
            continue;
        }
        t = end;
        v = vf;
        capv = cf;
        indi = ifine;
        rejects = 0;
        work.accepted_steps += 1;
        samples.push(Sample {
            time: t,
            node_volts: v.clone(),
            capacitor_volts: capv.clone(),
            inductor_amps: indi.clone(),
        });
        h = (h * if err == 0.0 {
            2.0
        } else {
            (0.9 / err.sqrt()).clamp(0.5, 2.0)
        })
        .clamp(o.min_step, o.max_step);
    }
    Ok(Report { samples, work })
}
fn valid_options(o: Options) -> bool {
    o.initial_step.is_finite()
        && o.min_step.is_finite()
        && o.max_step.is_finite()
        && o.abs_tol.is_finite()
        && o.abs_current_tol.is_finite()
        && o.rel_tol.is_finite()
        && o.min_step > 0.0
        && o.initial_step >= o.min_step
        && o.max_step >= o.initial_step
        && o.abs_tol > 0.0
        && o.abs_current_tol > 0.0
        && o.rel_tol >= 0.0
        && o.max_steps > 0
        && o.max_rejections > 0
}
fn ix(n: Node) -> Option<usize> {
    if n.0 == 0 {
        None
    } else {
        Some(n.0 - 1)
    }
}
type State = (Vec<f64>, BTreeMap<ElementId, f64>, BTreeMap<ElementId, f64>);
fn stamp_g(a: &mut [Vec<f64>], p: Node, q: Node, g: f64) {
    if let Some(i) = ix(p) {
        a[i][i] += g
    }
    if let Some(j) = ix(q) {
        a[j][j] += g
    }
    if let (Some(i), Some(j)) = (ix(p), ix(q)) {
        a[i][j] -= g;
        a[j][i] -= g
    }
}
fn stamp_branch(a: &mut [Vec<f64>], row: usize, p: Node, q: Node) {
    for (n, s) in [(p, 1.0), (q, -1.0)] {
        if let Some(i) = ix(n) {
            a[i][row] += s;
            a[row][i] += s
        }
    }
}
fn stamp_current_unknown(a: &mut [Vec<f64>], col: usize, p: Node, q: Node) {
    for (node, sign) in [(p, 1.0), (q, -1.0)] {
        if let Some(i) = ix(node) {
            a[i][col] += sign;
        }
    }
}
fn stamp_i(b: &mut [f64], p: Node, q: Node, i: f64) {
    if let Some(k) = ix(p) {
        b[k] -= i
    }
    if let Some(k) = ix(q) {
        b[k] += i
    }
}
fn initial_state(
    n: usize,
    es: &[Element],
    ic: &InitialConditions,
    t: f64,
    src: &dyn Fn(ElementId, f64) -> f64,
) -> Result<State, Error> {
    let mut branches: Vec<(ElementId, Node, Node, u8)> = Vec::new();
    for e in es {
        match *e {
            Element::VoltageSource { id, a, b } => branches.push((id, a, b, 0)),
            Element::Inductor { id, a, b, .. } => branches.push((id, a, b, 1)),
            Element::Capacitor { id, a, b, .. } => branches.push((id, a, b, 2)),
            _ => (),
        }
    }
    let dim = n - 1 + branches.len();
    let mut a = vec![vec![0.0; dim]; dim];
    let mut b = vec![0.0; dim];
    for e in es {
        match *e {
            Element::Resistor {
                a: p, b: q, ohms, ..
            } => stamp_g(&mut a, p, q, ohms.recip()),
            Element::CurrentSource { id, a: p, b: q } => {
                let x = src(id, t);
                if !x.is_finite() {
                    return Err(Error::InvalidInput);
                }
                stamp_i(&mut b, p, q, x)
            }
            _ => (),
        }
    }
    for (k, (id, p, q, kind)) in branches.iter().enumerate() {
        let row = n - 1 + k;
        match kind {
            1 => {
                stamp_current_unknown(&mut a, row, *p, *q);
                a[row][row] = 1.0;
                b[row] = *ic.inductor_amps.get(id).ok_or(Error::InvalidInput)?
            }
            2 => {
                stamp_branch(&mut a, row, *p, *q);
                b[row] = *ic.capacitor_volts.get(id).ok_or(Error::InvalidInput)?
            }
            _ => {
                stamp_branch(&mut a, row, *p, *q);
                let value = src(*id, t);
                if !value.is_finite() {
                    return Err(Error::InvalidInput);
                }
                b[row] = value;
            }
        }
    }
    let x = linear(a, b, true)?;
    let mut v = vec![0.0; n];
    v[1..].copy_from_slice(&x[..n - 1]);
    let mut cv = BTreeMap::new();
    let mut ii = BTreeMap::new();
    for e in es {
        match *e {
            Element::Capacitor { id, a: p, b: q, .. } => {
                let val = *ic.capacitor_volts.get(&id).ok_or(Error::InvalidInput)?;
                if ((v[p.0] - v[q.0]) - val).abs() > 1e-8 * (1.0 + val.abs()) {
                    return Err(Error::InitialInconsistent);
                }
                cv.insert(id, val);
            }
            Element::Inductor { id, .. } => {
                let k = branches
                    .iter()
                    .position(|x| x.0 == id)
                    .ok_or(Error::InvalidInput)?;
                ii.insert(id, x[n - 1 + k]);
            }
            _ => (),
        }
    }
    Ok((v, cv, ii))
}
fn advance(
    n: usize,
    es: &[Element],
    cv: &BTreeMap<ElementId, f64>,
    ii: &BTreeMap<ElementId, f64>,
    h: f64,
    t: f64,
    src: &dyn Fn(ElementId, f64) -> f64,
) -> Result<State, Error> {
    let br: Vec<&Element> = es
        .iter()
        .filter(|e| matches!(e, Element::Inductor { .. } | Element::VoltageSource { .. }))
        .collect();
    let d = n - 1 + br.len();
    let mut a = vec![vec![0.0; d]; d];
    let mut b = vec![0.0; d];
    for e in es {
        match *e {
            Element::Resistor {
                a: p, b: q, ohms, ..
            } => stamp_g(&mut a, p, q, 1.0 / ohms),
            Element::Capacitor {
                id,
                a: p,
                b: q,
                farads,
            } => {
                stamp_g(&mut a, p, q, farads / h);
                stamp_i(&mut b, p, q, -farads * cv[&id] / h)
            }
            Element::CurrentSource { id, a: p, b: q } => {
                let x = src(id, t);
                if !x.is_finite() {
                    return Err(Error::InvalidInput);
                }
                stamp_i(&mut b, p, q, x)
            }
            _ => (),
        }
    }
    for (k, e) in br.iter().enumerate() {
        let row = n - 1 + k;
        match **e {
            Element::Inductor {
                id,
                a: p,
                b: q,
                henries,
            } => {
                stamp_branch(&mut a, row, p, q);
                a[row][row] -= henries / h;
                b[row] -= henries * ii[&id] / h
            }
            Element::VoltageSource { id, a: p, b: q } => {
                stamp_branch(&mut a, row, p, q);
                let x = src(id, t);
                if !x.is_finite() {
                    return Err(Error::InvalidInput);
                }
                b[row] = x
            }
            _ => unreachable!(),
        }
    }
    let x = linear(a, b, false)?;
    let mut out = vec![0.0; n];
    out[1..].copy_from_slice(&x[..n - 1]);
    let mut nc = cv.clone();
    let mut ni = ii.clone();
    for e in es {
        match *e {
            Element::Capacitor { id, a: p, b: q, .. } => {
                nc.insert(id, out[p.0] - out[q.0]);
            }
            Element::Inductor { id, .. } => {
                let k = br
                    .iter()
                    .position(|e| matches!(e,Element::Inductor{id:x,..}if *x==id))
                    .unwrap();
                ni.insert(id, x[n - 1 + k]);
            }
            _ => (),
        }
    }
    Ok((out, nc, ni))
}
fn linear(mut a: Vec<Vec<f64>>, mut b: Vec<f64>, initial: bool) -> Result<Vec<f64>, Error> {
    let n = b.len();
    let mut column_scales = vec![1.0; n];

    // Equilibrate rows, then columns. This removes arbitrary SI-unit magnitude
    // differences before rank decisions and makes the pivot threshold relative.
    for i in 0..n {
        let scale = a[i].iter().map(|value| value.abs()).fold(0.0_f64, f64::max);
        if !scale.is_finite() || !b[i].is_finite() {
            return Err(Error::Singular);
        }
        if scale == 0.0 {
            if initial && b[i] != 0.0 {
                return Err(Error::InitialInconsistent);
            }
            continue;
        }
        for value in &mut a[i] {
            *value /= scale;
        }
        b[i] /= scale;
    }
    for j in 0..n {
        let scale = a.iter().map(|row| row[j].abs()).fold(0.0_f64, f64::max);
        if !scale.is_finite() {
            return Err(Error::Singular);
        }
        if scale > 0.0 {
            column_scales[j] = scale;
            for row in &mut a {
                row[j] /= scale;
            }
        }
    }
    if a.iter().flatten().any(|value| !value.is_finite()) {
        return Err(Error::Singular);
    }
    let mut row_scales: Vec<_> = a
        .iter()
        .map(|row| row.iter().map(|value| value.abs()).fold(0.0_f64, f64::max))
        .collect();
    let pivot_tolerance = 16.0 * f64::EPSILON * n as f64;

    for k in 0..n {
        let p = (k..n)
            .max_by(|&i, &j| {
                pivot_score(a[i][k], row_scales[i]).total_cmp(&pivot_score(a[j][k], row_scales[j]))
            })
            .ok_or(Error::Singular)?;
        let scaled_pivot = pivot_score(a[p][k], row_scales[p]);
        if !a[p][k].is_finite() || !scaled_pivot.is_finite() || scaled_pivot <= pivot_tolerance {
            if initial {
                let rhs_scale = b.iter().map(|value| value.abs()).fold(0.0_f64, f64::max);
                let rhs_tolerance = pivot_tolerance * rhs_scale;
                return Err(if (k..n).any(|i| b[i].abs() > rhs_tolerance) {
                    Error::InitialInconsistent
                } else {
                    Error::InitialNonUnique
                });
            }
            return Err(Error::Singular);
        }
        a.swap(k, p);
        b.swap(k, p);
        row_scales.swap(k, p);
        let pivot_row = a[k].clone();
        for i in k + 1..n {
            let f = a[i][k] / a[k][k];
            for (j, value) in a[i].iter_mut().enumerate().skip(k) {
                *value -= f * pivot_row[j]
            }
            b[i] -= f * b[k]
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s = (i + 1..n).fold(b[i], |s, j| s - a[i][j] * x[j]);
        x[i] = s / a[i][i];
        if !x[i].is_finite() {
            return Err(Error::Singular);
        }
    }
    for (value, scale) in x.iter_mut().zip(column_scales) {
        *value /= scale;
        if !value.is_finite() {
            return Err(Error::Singular);
        }
    }
    Ok(x)
}

fn pivot_score(pivot: f64, row_scale: f64) -> f64 {
    if row_scale == 0.0 {
        0.0
    } else {
        pivot.abs() / row_scale
    }
}
