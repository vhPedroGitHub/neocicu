//! Single-frequency linear modified nodal analysis with the exp(jωt)
//! convention. Prepare once to reuse the symbolic stamps across value changes.

mod complex;

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;

use neocicu_model::netlist::{ComponentRef, FlatNetlist, NetId};
use neocicu_model::ComponentKind;
use thiserror::Error;

use crate::dc::{
    self,
    sparse::{Scalar, SparseMatrix},
    DcError, Terminals,
};

pub use complex::Complex;

/// Evaluated component data in base SI units. Sources are rectangular
/// phasors with the same terminal polarity as in [`crate::dc`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Resistance(f64),
    Capacitance(f64),
    Inductance(f64),
    Voltage(Complex),
    Current(Complex),
}

/// Complex node voltages relative to ground and currents from positive
/// to negative terminals, in volts and amperes respectively.
#[derive(Debug, Clone, PartialEq)]
pub struct Solution {
    pub node_voltages: BTreeMap<NetId, Complex>,
    pub branch_currents: BTreeMap<ComponentRef, Complex>,
    /// Largest KCL imbalance magnitude, including at ground, in amperes.
    pub max_kcl_residual_amps: f64,
    /// Largest voltage-source or inductor constraint error magnitude, in volts.
    pub max_voltage_residual_volts: f64,
}

#[derive(Debug, Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum AcError {
    #[error("frequency must be nonnegative and finite with finite angular frequency")]
    InvalidFrequency,
    #[error("{component:?} has unsupported linear AC kind {kind:?}")]
    UnsupportedKind {
        component: ComponentRef,
        kind: ComponentKind,
    },
    #[error("missing numeric value for {0:?}")]
    MissingValue(ComponentRef),
    #[error("numeric value supplied for unknown component {0:?}")]
    UnknownValue(ComponentRef),
    #[error("wrong value kind or invalid numeric value for {0:?}")]
    InvalidValue(ComponentRef),
    #[error(transparent)]
    Linear(#[from] DcError),
}

struct Branch {
    id: ComponentRef,
    kind: ComponentKind,
    // Ground uses the final voltage slot, outside the matrix node unknowns.
    positive: usize,
    negative: usize,
    current_unknown: Option<usize>,
    // Row, slot in the assembled matrix template, multiplier.
    stamps: Vec<(usize, usize, f64)>,
}

/// Owned symbolic circuit topology. Construction fixes the canonical node and
/// branch ordering, matrix coordinates, and stamp destinations. Each solve
/// fills a fresh numeric matrix and recomputes row pivoting and LU fill.
/// Prepare again after rewiring or changing component kinds or terminal roles.
pub struct Prepared {
    nodes: Vec<NetId>,
    branches: Vec<Branch>,
    matrix: SparseMatrix<Complex>,
}

/// Prepare and solve a single linear circuit at a frequency in Hz.
pub fn solve(
    netlist: &FlatNetlist<'_>,
    terminals: &BTreeMap<ComponentRef, Terminals>,
    frequency_hz: f64,
    values: &BTreeMap<ComponentRef, Value>,
) -> Result<Solution, AcError> {
    Prepared::new(netlist, terminals)?.solve(frequency_hz, values)
}

impl Prepared {
    /// Compile explicit topology. Component parameter values are supplied to
    /// [`Self::solve`], independently of the model's display values.
    pub fn new(
        netlist: &FlatNetlist<'_>,
        terminals: &BTreeMap<ComponentRef, Terminals>,
    ) -> Result<Self, AcError> {
        use ComponentKind::{Capacitor, CurrentSource, Inductor, Resistor, VoltageSource};

        dc::validate_inputs(netlist, terminals)?;
        let mut topology = Vec::new();
        let mut nets = BTreeSet::new();
        let mut constrained = 0;
        for (id, component) in netlist.components() {
            let kind = component.kind;
            match kind {
                Inductor | VoltageSource => constrained += 1,
                Resistor | Capacitor | CurrentSource => {}
                _ => {
                    return Err(AcError::UnsupportedKind {
                        component: id.clone(),
                        kind,
                    });
                }
            }
            let (p, m) = dc::branch_nets(netlist, terminals, id, component)?;
            nets.extend([p, m]);
            topology.push((id, kind, p, m));
        }
        nets.remove(&NetId::Ground);
        let ground = nets.len();
        let n = ground
            .checked_add(constrained)
            .ok_or(DcError::MatrixTooLarge)?;
        let mut matrix = SparseMatrix::new(n)?;
        let nodes: Vec<_> = nets.into_iter().cloned().chain([NetId::Ground]).collect();
        let indices: BTreeMap<_, _> = nodes.iter().enumerate().map(|(i, net)| (net, i)).collect();
        let mut next_current = ground;
        let mut branches = Vec::with_capacity(topology.len());
        for (id, kind, p, m) in topology {
            let (positive, negative) = (indices[p], indices[m]);
            let mut stamps = Vec::new();
            let mut current_unknown = None;
            match kind {
                Resistor | Capacitor if positive != negative => {
                    for (row, other) in [(positive, negative), (negative, positive)] {
                        if row != ground {
                            stamps.push((row, row, 1.0));
                            if other != ground {
                                stamps.push((row, other, -1.0));
                            }
                        }
                    }
                }
                CurrentSource if positive != negative => {
                    for (row, sign) in [(positive, -1.0), (negative, 1.0)] {
                        if row != ground {
                            stamps.push((row, n, sign));
                        }
                    }
                }
                Inductor | VoltageSource => {
                    let i = next_current;
                    next_current += 1;
                    current_unknown = Some(i);
                    if positive != negative {
                        for (row, sign) in [(positive, 1.0), (negative, -1.0)] {
                            if row != ground {
                                let value = Complex::new(sign, 0.0);
                                matrix.add(row, i, value)?;
                                matrix.add(i, row, value)?;
                            }
                        }
                    }
                    if kind == Inductor {
                        stamps.push((i, i, -1.0));
                    } else {
                        stamps.push((i, n, 1.0));
                    }
                }
                _ => {}
            }
            for &(row, column, _) in &stamps {
                matrix.add(row, column, Complex::default())?;
            }
            branches.push(Branch {
                id: id.clone(),
                kind,
                positive,
                negative,
                current_unknown,
                stamps,
            });
        }
        for branch in &mut branches {
            for (row, column, _) in &mut branch.stamps {
                *column = matrix.slot(*row, *column);
            }
        }
        Ok(Self {
            nodes,
            branches,
            matrix,
        })
    }

    /// Solve with one value per prepared component, keyed by scoped ID.
    /// R, L and C must be positive and finite. At 0 Hz capacitors are open
    /// circuits and inductors are shorts. A floating node or redundant ideal
    /// constraint can make the resulting system singular.
    pub fn solve(
        &self,
        frequency_hz: f64,
        values: &BTreeMap<ComponentRef, Value>,
    ) -> Result<Solution, AcError> {
        let omega = TAU * frequency_hz;
        if frequency_hz < 0.0 || !omega.is_finite() {
            return Err(AcError::InvalidFrequency);
        }
        for id in values.keys() {
            if self.branches.binary_search_by(|b| b.id.cmp(id)).is_err() {
                return Err(AcError::UnknownValue(id.clone()));
            }
        }
        let mut matrix = self.matrix.clone();
        let mut coefficients = Vec::with_capacity(self.branches.len());
        for branch in &self.branches {
            let value = values
                .get(&branch.id)
                .ok_or_else(|| AcError::MissingValue(branch.id.clone()))?;
            let coefficient = branch.coefficient(*value, omega)?;
            for &(row, slot, sign) in &branch.stamps {
                matrix.add_at(row, slot, coefficient.scale(sign))?;
            }
            coefficients.push(coefficient);
        }
        let solved = matrix.solve()?;
        self.solution(&solved, coefficients)
    }

    fn solution(
        &self,
        solved: &[Complex],
        coefficients: Vec<Complex>,
    ) -> Result<Solution, AcError> {
        let ground = self.nodes.len() - 1;
        let voltage = |i| {
            if i == ground {
                Complex::default()
            } else {
                solved[i]
            }
        };
        let node_voltages = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, net)| (net.clone(), voltage(i)))
            .collect();
        let mut branch_currents = BTreeMap::new();
        let mut balance = vec![Complex::default(); self.nodes.len()];
        let mut max_voltage: f64 = 0.0;
        for (branch, coefficient) in self.branches.iter().zip(coefficients) {
            let p = branch.positive;
            let m = branch.negative;
            let drop = voltage(p) - voltage(m);
            let current = if let Some(i) = branch.current_unknown {
                let current = solved[i];
                let imposed = if branch.kind == ComponentKind::Inductor {
                    coefficient * current
                } else {
                    coefficient
                };
                max_voltage = max_voltage.max(dc::finite((drop - imposed).norm())?);
                current
            } else if branch.kind == ComponentKind::CurrentSource {
                coefficient
            } else {
                coefficient * drop
            }
            .checked()?;
            if p != m {
                balance[p] = (balance[p] + current).checked()?;
                balance[m] = (balance[m] - current).checked()?;
            }
            branch_currents.insert(branch.id.clone(), current);
        }
        let max_kcl = balance.into_iter().try_fold(0.0_f64, |max, x| {
            Ok::<_, DcError>(max.max(dc::finite(x.norm())?))
        })?;
        Ok(Solution {
            node_voltages,
            branch_currents,
            max_kcl_residual_amps: max_kcl,
            max_voltage_residual_volts: max_voltage,
        })
    }
}

impl Branch {
    fn coefficient(&self, value: Value, omega: f64) -> Result<Complex, AcError> {
        use ComponentKind::{Capacitor, CurrentSource, Inductor, Resistor, VoltageSource};

        let positive = |x: f64| x.is_finite() && x > 0.0;
        let coefficient = match (self.kind, value) {
            (Resistor, Value::Resistance(r)) if positive(r) && r.recip().is_finite() => {
                Complex::new(r.recip(), 0.0)
            }
            (Capacitor, Value::Capacitance(c)) if positive(c) => Complex::new(0.0, omega * c),
            (Inductor, Value::Inductance(l)) if positive(l) => Complex::new(0.0, omega * l),
            (VoltageSource, Value::Voltage(v)) if v.is_finite() => v,
            (CurrentSource, Value::Current(i)) if i.is_finite() => i,
            _ => return Err(AcError::InvalidValue(self.id.clone())),
        };
        Ok(coefficient.checked()?)
    }
}
