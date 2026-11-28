//! Deterministic linear DC operating points using modified nodal analysis.
//!
//! The adapter accepts only ideal two-terminal resistors, independent voltage
//! sources and independent current sources. Terminal roles are supplied by
//! the caller using stable pin IDs; pin order, names and kinds are not used
//! to infer polarity. See [`solve`] for the input and output contract.

use std::collections::{BTreeMap, BTreeSet};

use neocicu_model::netlist::{ComponentRef, FlatNetlist, NetId};
use neocicu_model::{Component, ComponentKind, PinId, Unit};
use thiserror::Error;

mod sparse;
#[cfg(test)]
mod tests;

/// Ordered terminal roles for a component instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminals {
    pub positive: PinId,
    pub negative: PinId,
}

/// Voltages and currents in SI units, keyed by canonical net and instance IDs.
#[derive(Debug, Clone, PartialEq)]
pub struct OperatingPoint {
    /// Ground (exactly zero) followed by participating nets in [`NetId`] order.
    pub node_voltages: BTreeMap<NetId, f64>,
    /// Current from the positive terminal to the negative terminal, for each
    /// component. A voltage source delivering power at positive voltage has
    /// negative branch current (current exits its positive terminal).
    pub branch_currents: BTreeMap<ComponentRef, f64>,
    /// Largest absolute net current imbalance, in amperes (including ground).
    pub max_kcl_residual_amps: f64,
    /// Largest absolute voltage-source constraint error, in volts (zero
    /// without voltage sources).
    pub max_voltage_residual_volts: f64,
}

/// Input validation, allocation, and numerical errors for a DC solve.
#[derive(Debug, Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum DcError {
    #[error("DC analysis requires an explicit ground declaration")]
    MissingGround,
    #[error("terminal assignment refers to unknown component {0:?}")]
    UnknownComponent(ComponentRef),
    #[error("{component:?} has unsupported DC kind {kind:?}")]
    UnsupportedKind {
        component: ComponentRef,
        kind: ComponentKind,
    },
    #[error("missing terminal assignment for {0:?}")]
    MissingTerminals(ComponentRef),
    #[error("{0:?} must have exactly two declared pins assigned distinct terminal roles")]
    InvalidTerminals(ComponentRef),
    #[error("pin {pin:?} on {component:?} is unconnected")]
    UnconnectedPin { component: ComponentRef, pin: PinId },
    #[error(
        "{component:?} requires exactly one finite numeric {parameter:?} parameter in {unit:?}"
    )]
    InvalidParameter {
        component: ComponentRef,
        parameter: &'static str,
        unit: Unit,
    },
    #[error("{0:?} requires positive resistance with finite conductance")]
    InvalidResistance(ComponentRef),
    #[error("DC matrix is too large to allocate")]
    MatrixTooLarge,
    #[error("DC system is singular or numerically near-singular at pivot column {column}")]
    Singular { column: usize },
    #[error("non-finite arithmetic in DC assembly, solve, or residual evaluation")]
    NonFiniteArithmetic,
}

#[derive(Clone, Copy)]
enum Device {
    Resistor(f64), // conductance, siemens
    VoltageSource(f64),
    CurrentSource(f64),
}

struct Branch<'a> {
    id: &'a ComponentRef,
    positive: &'a NetId,
    negative: &'a NetId,
    device: Device,
}

/// Solve the linear DC operating point of a flattened design.
///
/// Each scoped component must have exactly two declared pins with an explicit
/// terminal assignment. Neither may be unconnected; a missing mapping is
/// never treated as ground. The design must declare [`NetId::Ground`].
/// Non-ground nets without a component terminal are omitted, not assigned a
/// fictitious voltage.
///
/// Required typed parameters (already evaluated, in base units):
/// `resistance` ([`Unit::Ohm`], strictly positive, with finite reciprocal),
/// `voltage` ([`Unit::Volt`]), or `current` ([`Unit::Ampere`]), respectively.
/// Source values may be positive, negative or zero. This ideal analysis reads
/// only the required parameter; it does not parse raw display values or
/// evaluate expressions, external models or additional parameters.
///
/// Voltage sources impose `V(positive) - V(negative) = voltage`. Positive
/// current sources conduct from positive to negative (withdraw current at
/// positive and inject at negative). Non-ground node voltages are unknowns in
/// [`NetId`] order, then voltage-source currents in [`ComponentRef`] order.
///
/// The sparse solver uses row equilibration and partial pivoting. It reports
/// tiny pivots as singular rather than regularizing floating circuits or
/// redundant/conflicting ideal source constraints. The pivot column is zero
/// based in the unknown ordering above. Residuals report absolute physical
/// equation errors; they are not a condition estimate or an accuracy guarantee.
/// The solver returns [`DcError::MatrixTooLarge`] above 250,000 unknowns or
/// 2,000,000 distinct matrix coordinates created by stamps and elimination.
pub fn solve(
    netlist: &FlatNetlist<'_>,
    terminals: &BTreeMap<ComponentRef, Terminals>,
) -> Result<OperatingPoint, DcError> {
    solve_with::<sparse::Sparse>(netlist, terminals)
}

fn solve_with<M: Matrix>(
    netlist: &FlatNetlist<'_>,
    terminals: &BTreeMap<ComponentRef, Terminals>,
) -> Result<OperatingPoint, DcError> {
    if !netlist.nets().contains_key(&NetId::Ground) {
        return Err(DcError::MissingGround);
    }
    if let Some(id) = terminals
        .keys()
        .find(|id| !netlist.components().contains_key(*id))
    {
        return Err(DcError::UnknownComponent(id.clone()));
    }
    let branches = netlist
        .components()
        .iter()
        .map(|(id, component)| adapt(netlist, terminals, id, component))
        .collect::<Result<Vec<_>, _>>()?;
    solve_branches::<M>(&branches)
}

fn adapt<'a>(
    netlist: &'a FlatNetlist<'_>,
    terminals: &BTreeMap<ComponentRef, Terminals>,
    id: &'a ComponentRef,
    component: &Component,
) -> Result<Branch<'a>, DcError> {
    use ComponentKind::{CurrentSource, Resistor, VoltageSource};
    let (parameter, unit) = match component.kind {
        Resistor => ("resistance", Unit::Ohm),
        VoltageSource => ("voltage", Unit::Volt),
        CurrentSource => ("current", Unit::Ampere),
        kind => {
            return Err(DcError::UnsupportedKind {
                component: id.clone(),
                kind,
            });
        }
    };
    let pair = terminals
        .get(id)
        .ok_or_else(|| DcError::MissingTerminals(id.clone()))?;
    if component.pins.len() != 2
        || pair.positive == pair.negative
        || [&pair.positive, &pair.negative]
            .iter()
            .any(|role| component.pin(role.as_str()).is_none())
    {
        return Err(DcError::InvalidTerminals(id.clone()));
    }
    let net = |pin: &PinId| {
        netlist
            .net_for_pin(id, pin)
            .ok_or_else(|| DcError::UnconnectedPin {
                component: id.clone(),
                pin: pin.clone(),
            })
    };
    let positive = net(&pair.positive)?;
    let negative = net(&pair.negative)?;
    let mut parameters = component.parameters.iter().filter(|p| p.name == parameter);
    let value = parameters
        .next()
        .filter(|p| p.unit == unit && parameters.next().is_none())
        .and_then(|p| p.value.as_f64())
        .filter(|v| v.is_finite())
        .ok_or_else(|| DcError::InvalidParameter {
            component: id.clone(),
            parameter,
            unit,
        })?;
    let device = match component.kind {
        Resistor => {
            let conductance = value.recip();
            if value <= 0.0 || !conductance.is_finite() {
                return Err(DcError::InvalidResistance(id.clone()));
            }
            Device::Resistor(conductance)
        }
        VoltageSource => Device::VoltageSource(value),
        CurrentSource => Device::CurrentSource(value),
        _ => unreachable!("kind checked before terminal and parameter validation"),
    };
    Ok(Branch {
        id,
        positive,
        negative,
        device,
    })
}

fn index<'a>(branches: &[Branch<'a>]) -> Result<(BTreeMap<&'a NetId, usize>, usize), DcError> {
    let nodes: BTreeSet<_> = branches
        .iter()
        .flat_map(|b| [b.positive, b.negative])
        .filter(|n| **n != NetId::Ground)
        .collect();
    let indices: BTreeMap<_, _> = nodes.into_iter().enumerate().map(|(i, n)| (n, i)).collect();
    let source_count = branches
        .iter()
        .filter(|b| matches!(b.device, Device::VoltageSource(_)))
        .count();
    let n = indices
        .len()
        .checked_add(source_count)
        .ok_or(DcError::MatrixTooLarge)?;
    Ok((indices, n))
}

trait Matrix: Sized {
    fn new(n: usize) -> Result<Self, DcError>;
    fn add(&mut self, row: usize, column: usize, x: f64) -> Result<(), DcError>;
    fn solve(self) -> Result<Vec<f64>, DcError>;
}

fn stamp(
    branches: &[Branch<'_>],
    indices: &BTreeMap<&NetId, usize>,
    n: usize,
    matrix: &mut impl Matrix,
) -> Result<(), DcError> {
    let mut source = indices.len();
    for branch in branches {
        let p = indices.get(branch.positive).copied();
        let m = indices.get(branch.negative).copied();
        match branch.device {
            Device::Resistor(g) if p != m => {
                for (row, other) in [(p, m), (m, p)] {
                    if let Some(i) = row {
                        matrix.add(i, i, g)?;
                        if let Some(j) = other {
                            matrix.add(i, j, -g)?;
                        }
                    }
                }
            }
            Device::CurrentSource(amps) if p != m => {
                for (row, injection) in [(p, -amps), (m, amps)] {
                    if let Some(i) = row {
                        matrix.add(i, n, injection)?;
                    }
                }
            }
            Device::VoltageSource(volts) => {
                // Equal terminals contribute no incidence; the resulting zero
                // row/column correctly diagnoses a redundant/conflicting source.
                if p != m {
                    for (row, sign) in [(p, 1.0), (m, -1.0)] {
                        if let Some(i) = row {
                            matrix.add(i, source, sign)?;
                            matrix.add(source, i, sign)?;
                        }
                    }
                }
                matrix.add(source, n, volts)?;
                source += 1;
            }
            _ => {} // Same-net resistor/current source has no net injection.
        }
    }
    Ok(())
}

fn solve_branches<M: Matrix>(branches: &[Branch<'_>]) -> Result<OperatingPoint, DcError> {
    let (indices, n) = index(branches)?;
    let mut matrix = M::new(n)?;
    stamp(branches, &indices, n, &mut matrix)?;
    let solved = matrix.solve()?;
    let mut node_voltages = BTreeMap::from([(NetId::Ground, 0.0)]);
    node_voltages.extend(indices.iter().map(|(&net, &i)| (net.clone(), solved[i])));

    let mut balance = vec![0.0; indices.len() + 1]; // Last entry is ground.
    let mut branch_currents = BTreeMap::new();
    let mut max_voltage_residual_volts: f64 = 0.0;
    let mut source_currents = solved[indices.len()..].iter();
    for b in branches {
        let current = match b.device {
            Device::Resistor(g) => (node_voltages[b.positive] - node_voltages[b.negative]) * g,
            Device::CurrentSource(i) => i,
            Device::VoltageSource(v) => {
                let residual = node_voltages[b.positive] - node_voltages[b.negative] - v;
                max_voltage_residual_volts =
                    max_voltage_residual_volts.max(finite(residual)?.abs());
                *source_currents.next().expect("one unknown per source")
            }
        };
        branch_currents.insert(b.id.clone(), finite(current)?);
        if b.positive != b.negative {
            balance[indices.get(b.positive).copied().unwrap_or(indices.len())] += current;
            balance[indices.get(b.negative).copied().unwrap_or(indices.len())] -= current;
        }
    }
    let max_kcl_residual_amps = balance
        .into_iter()
        .try_fold(0.0_f64, |max, x| Ok(max.max(finite(x)?.abs())))?;
    Ok(OperatingPoint {
        node_voltages,
        branch_currents,
        max_kcl_residual_amps,
        max_voltage_residual_volts,
    })
}

fn finite(value: f64) -> Result<f64, DcError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(DcError::NonFiniteArithmetic)
    }
}

/// Row-major augmented matrix [A | b], consumed by Gaussian elimination.
#[cfg(test)]
struct Augmented {
    width: usize,
    data: Vec<f64>,
}

#[cfg(test)]
impl Matrix for Augmented {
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
        self.data[row * self.width + column] += x;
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
                let factor = row[k] / pivot_row[k];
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
