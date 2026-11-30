//! Explicit temperature, self-heating, and aging relations for component models.
//! Parameters are supplied by the caller; no material constants are guessed.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThermalNode {
    pub temperature_kelvin: f64,
    pub heat_capacity_j_per_kelvin: f64,
    pub ambient_conductance_w_per_kelvin: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThermalLink {
    pub a: usize,
    pub b: usize,
    pub conductance_w_per_kelvin: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TemperatureCoefficient {
    pub reference_kelvin: f64,
    pub linear_per_kelvin: f64,
    pub quadratic_per_kelvin_squared: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    InvalidInput,
    Singular,
}

pub fn apply_temperature_coefficient(
    nominal: f64,
    temperature_kelvin: f64,
    coefficient: TemperatureCoefficient,
) -> Result<f64, Error> {
    if !nominal.is_finite()
        || !temperature_kelvin.is_finite()
        || temperature_kelvin < 0.0
        || !coefficient.reference_kelvin.is_finite()
        || coefficient.reference_kelvin < 0.0
        || !coefficient.linear_per_kelvin.is_finite()
        || !coefficient.quadratic_per_kelvin_squared.is_finite()
    {
        return Err(Error::InvalidInput);
    }
    let delta = temperature_kelvin - coefficient.reference_kelvin;
    let value = nominal
        * (1.0
            + coefficient.linear_per_kelvin * delta
            + coefficient.quadratic_per_kelvin_squared * delta * delta);
    value
        .is_finite()
        .then_some(value)
        .ok_or(Error::InvalidInput)
}

/// Advance a lumped thermal RC network by one implicit Euler step.
/// `power_w` supplies nonnegative heat input per node. Node zero is an
/// ambient-coupled thermal node according to its declared conductance.
pub fn advance_thermal_network(
    nodes: &[ThermalNode],
    links: &[ThermalLink],
    power_w: &[f64],
    step_seconds: f64,
    ambient_kelvin: f64,
) -> Result<Vec<f64>, Error> {
    let count = nodes.len();
    if count == 0
        || count > 256
        || power_w.len() != count
        || !step_seconds.is_finite()
        || step_seconds <= 0.0
        || !ambient_kelvin.is_finite()
        || ambient_kelvin < 0.0
        || nodes.iter().any(|n| {
            !n.temperature_kelvin.is_finite()
                || n.temperature_kelvin < 0.0
                || !n.heat_capacity_j_per_kelvin.is_finite()
                || n.heat_capacity_j_per_kelvin <= 0.0
                || !n.ambient_conductance_w_per_kelvin.is_finite()
                || n.ambient_conductance_w_per_kelvin < 0.0
        })
        || power_w.iter().any(|p| !p.is_finite() || *p < 0.0)
        || links.iter().any(|l| {
            l.a >= count
                || l.b >= count
                || l.a == l.b
                || !l.conductance_w_per_kelvin.is_finite()
                || l.conductance_w_per_kelvin <= 0.0
        })
    {
        return Err(Error::InvalidInput);
    }
    let mut matrix = vec![vec![0.0; count]; count];
    let mut rhs = vec![0.0; count];
    for (i, (node, power)) in nodes.iter().zip(power_w).enumerate() {
        let capacity_rate = node.heat_capacity_j_per_kelvin / step_seconds;
        matrix[i][i] += capacity_rate + node.ambient_conductance_w_per_kelvin;
        rhs[i] = capacity_rate * node.temperature_kelvin
            + power
            + node.ambient_conductance_w_per_kelvin * ambient_kelvin;
    }
    for link in links {
        let g = link.conductance_w_per_kelvin;
        matrix[link.a][link.a] += g;
        matrix[link.b][link.b] += g;
        matrix[link.a][link.b] -= g;
        matrix[link.b][link.a] -= g;
    }
    for pivot in 0..count {
        let row = (pivot..count)
            .max_by(|a, b| matrix[*a][pivot].abs().total_cmp(&matrix[*b][pivot].abs()))
            .ok_or(Error::Singular)?;
        if matrix[row][pivot].abs() <= f64::MIN_POSITIVE {
            return Err(Error::Singular);
        }
        matrix.swap(pivot, row);
        rhs.swap(pivot, row);
        let divisor = matrix[pivot][pivot];
        for value in matrix[pivot].iter_mut().skip(pivot) {
            *value /= divisor;
        }
        rhs[pivot] /= divisor;
        let pivot_row = matrix[pivot].clone();
        for other in 0..count {
            if other == pivot {
                continue;
            }
            let factor = matrix[other][pivot];
            for (value, pivot_value) in matrix[other]
                .iter_mut()
                .skip(pivot)
                .zip(&pivot_row[pivot..])
            {
                *value -= factor * *pivot_value;
            }
            rhs[other] -= factor * rhs[pivot];
        }
    }
    if rhs
        .iter()
        .any(|temperature| !temperature.is_finite() || *temperature < 0.0)
    {
        return Err(Error::Singular);
    }
    Ok(rhs)
}

/// Arrhenius acceleration factor for an explicitly supplied activation energy.
/// It is relative to `reference_kelvin`; factor 1 means no acceleration.
pub fn arrhenius_acceleration(
    temperature_kelvin: f64,
    reference_kelvin: f64,
    activation_energy_j_per_mol: f64,
    gas_constant_j_per_mol_kelvin: f64,
) -> Option<f64> {
    if !temperature_kelvin.is_finite()
        || temperature_kelvin <= 0.0
        || !reference_kelvin.is_finite()
        || reference_kelvin <= 0.0
        || !activation_energy_j_per_mol.is_finite()
        || activation_energy_j_per_mol < 0.0
        || !gas_constant_j_per_mol_kelvin.is_finite()
        || gas_constant_j_per_mol_kelvin <= 0.0
    {
        return None;
    }
    let exponent = activation_energy_j_per_mol / gas_constant_j_per_mol_kelvin
        * (1.0 / reference_kelvin - 1.0 / temperature_kelvin);
    let factor = exponent.exp();
    factor.is_finite().then_some(factor)
}

/// Convert elapsed reference-condition time into equivalent aged time.
pub fn aged_equivalent_seconds(elapsed_seconds: f64, acceleration_factor: f64) -> Option<f64> {
    if !elapsed_seconds.is_finite()
        || elapsed_seconds < 0.0
        || !acceleration_factor.is_finite()
        || acceleration_factor < 0.0
    {
        return None;
    }
    let aged = elapsed_seconds * acceleration_factor;
    aged.is_finite().then_some(aged)
}
