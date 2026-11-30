//! Lumped R/L/C extraction from caller-bound layout geometry.
//!
//! Traces use uniform rectangular cross sections and caller-supplied DC
//! resistivity. The caller supplies per-length inductance and pair coupling
//! from measurements or a separate field calculation. This model covers
//! electrically short routes with constant parameters and a chosen return
//! path. The caller partitions distributed routes into suitable sections.

use thiserror::Error;

use crate::transient::{Element, ElementId, InitialConditions, Node};

/// One layout trace between two existing electrical nodes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trace<'a> {
    pub terminals: [Node; 2],
    /// Ordered centerline vertices in metres, including elevation changes.
    pub centerline_m: &'a [[f64; 3]],
    pub width_m: f64,
    pub thickness_m: f64,
    pub resistivity_ohm_m: f64,
    /// Inductance per metre for the caller's return-path model. Zero omits L.
    pub inductance_h_per_m: f64,
    /// Current from the first to the second terminal. Used when L is present.
    pub initial_current_a: f64,
}

/// Capacitive coupling between two selected electrical nodes on nearby traces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceCoupling {
    pub terminals: [Node; 2],
    /// Coupled span measured along the selected traces.
    pub overlap_m: f64,
    /// Capacitance per metre from the chosen geometry and dielectric.
    pub capacitance_f_per_m: f64,
    /// Initial voltage of the first terminal relative to the second.
    pub initial_voltage_v: f64,
}

/// A capacitor with an optional series resistor and inductor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Capacitor {
    pub terminals: [Node; 2],
    pub capacitance_f: f64,
    /// Equivalent series resistance. Zero omits R.
    pub esr_ohms: f64,
    /// Equivalent series inductance. Zero omits L.
    pub esl_h: f64,
    /// Initial voltage across the ideal capacitor, oriented first to second.
    pub initial_voltage_v: f64,
    /// Initial current from the first terminal to the second. Used with ESL.
    pub initial_current_a: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Extracted {
    /// Total number of nodes including any new internal nodes.
    pub node_count: usize,
    pub elements: Vec<Element>,
    pub initial: InitialConditions,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("terminals must be distinct and refer to existing electrical nodes")]
    InvalidTerminals,
    #[error("trace centerline or material/section values are invalid")]
    InvalidTrace,
    #[error("coupling span, capacitance, or initial voltage is invalid")]
    InvalidCoupling,
    #[error("capacitance, series impedance, or initial state is invalid")]
    InvalidCapacitor,
    #[error("frequency or relative permeability is invalid")]
    InvalidSkinEffect,
    #[error("internal node or element ID overflow")]
    IdOverflow,
}

/// Build transient elements in trace, coupling, and capacitor order.
///
/// Resistance is resistivity times length divided by cross-sectional area.
/// Inductance and coupling capacitance are their per-length values times the
/// trace length and overlap length, respectively. Number existing nodes from
/// 0 through `existing_node_count - 1`, with node 0 as global ground. For
/// supply integrity, use separate power and return traces to local rail and
/// ground nodes, and connect the load and its decoupling across those nodes.
///
/// Append the returned elements and initial states to the base circuit. The
/// caller reserves element IDs from `first_element_id` onward for extraction.
/// Capacitor chains are oriented first-to-second in R, L, C order.
pub fn extract(
    existing_node_count: usize,
    first_element_id: ElementId,
    traces: &[Trace<'_>],
    couplings: &[TraceCoupling],
    capacitors: &[Capacitor],
) -> Result<Extracted, Error> {
    let mut output = Extracted {
        node_count: existing_node_count,
        elements: Vec::new(),
        initial: InitialConditions::default(),
    };
    for trace in traces {
        validate_terminals(trace.terminals, existing_node_count)?;
        output.add_trace(trace, first_element_id)?;
    }
    for coupling in couplings {
        validate_terminals(coupling.terminals, existing_node_count)?;
        let farads = coupling.overlap_m * coupling.capacitance_f_per_m;
        if !positive(coupling.overlap_m)
            || !positive(coupling.capacitance_f_per_m)
            || !positive(farads)
            || !coupling.initial_voltage_v.is_finite()
        {
            return Err(Error::InvalidCoupling);
        }
        output.add_capacitance(
            coupling.terminals,
            farads,
            coupling.initial_voltage_v,
            first_element_id,
        )?;
    }
    for capacitor in capacitors {
        validate_terminals(capacitor.terminals, existing_node_count)?;
        output.add_capacitor(capacitor, first_element_id)?;
    }
    Ok(output)
}

/// Estimate the AC resistance of a rectangular trace including skin effect.
///
/// Uses the classical skin depth `sqrt(rho / (pi * f * mu))` and assumes
/// current is confined to a layer of that depth along the conductor perimeter.
/// This is a first-order, isolated-conductor approximation: it does not model
/// proximity effect, roughness, plating, or frequency-dependent return paths.
/// At frequencies where the skin depth exceeds both section dimensions, the
/// result approaches the trace's DC resistance.
pub fn skin_effect_resistance_ohms(
    trace: &Trace<'_>,
    frequency_hz: f64,
    relative_permeability: f64,
) -> Result<f64, Error> {
    if !positive(frequency_hz) || !positive(relative_permeability) {
        return Err(Error::InvalidSkinEffect);
    }
    let length = trace_length(trace.centerline_m);
    if !positive(length)
        || !positive(trace.width_m)
        || !positive(trace.thickness_m)
        || !positive(trace.resistivity_ohm_m)
    {
        return Err(Error::InvalidTrace);
    }

    const VACUUM_PERMEABILITY_H_PER_M: f64 = 1.256_637_062_12e-6;
    let skin_depth = (trace.resistivity_ohm_m
        / (std::f64::consts::PI
            * frequency_hz
            * VACUUM_PERMEABILITY_H_PER_M
            * relative_permeability))
        .sqrt();
    let area = trace.width_m * trace.thickness_m;
    // Perimeter-times-depth gives the conducting shell area. Cap at the full
    // cross section so the estimate transitions to the DC value at low f.
    let effective_area = (2.0 * skin_depth * (trace.width_m + trace.thickness_m)).min(area);
    let dc_resistance = trace.resistivity_ohm_m * length / area;
    let ac_resistance = dc_resistance * (area / effective_area);
    if positive(ac_resistance) {
        Ok(ac_resistance)
    } else {
        Err(Error::InvalidSkinEffect)
    }
}

fn validate_terminals([a, b]: [Node; 2], existing_node_count: usize) -> Result<(), Error> {
    if a == b || a.0 >= existing_node_count || b.0 >= existing_node_count {
        Err(Error::InvalidTerminals)
    } else {
        Ok(())
    }
}

fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

fn nonnegative(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

fn trace_length(points: &[[f64; 3]]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2])
        })
        .sum()
}

impl Extracted {
    fn next_id(&self, first: ElementId) -> Result<ElementId, Error> {
        first
            .checked_add(self.elements.len())
            .ok_or(Error::IdOverflow)
    }

    fn add_node(&mut self) -> Result<Node, Error> {
        let node = Node(self.node_count);
        self.node_count = self.node_count.checked_add(1).ok_or(Error::IdOverflow)?;
        Ok(node)
    }

    fn add_trace(&mut self, trace: &Trace<'_>, first: ElementId) -> Result<(), Error> {
        let length = trace_length(trace.centerline_m);
        let ohms = (trace.resistivity_ohm_m / trace.thickness_m) * (length / trace.width_m);
        let henries = length * trace.inductance_h_per_m;
        if !positive(length)
            || !positive(trace.width_m)
            || !positive(trace.thickness_m)
            || !positive(trace.resistivity_ohm_m)
            || !positive(ohms)
            || !nonnegative(trace.inductance_h_per_m)
            || (trace.inductance_h_per_m > 0.0 && !positive(henries))
            || !trace.initial_current_a.is_finite()
        {
            return Err(Error::InvalidTrace);
        }
        let [a, b] = trace.terminals;
        let junction = if henries > 0.0 { self.add_node()? } else { b };
        let id = self.next_id(first)?;
        self.elements.push(Element::Resistor {
            id,
            a,
            b: junction,
            ohms,
        });
        if henries > 0.0 {
            self.add_inductance([junction, b], henries, trace.initial_current_a, first)?;
        }
        Ok(())
    }

    fn add_capacitor(&mut self, capacitor: &Capacitor, first: ElementId) -> Result<(), Error> {
        if !positive(capacitor.capacitance_f)
            || !nonnegative(capacitor.esr_ohms)
            || !nonnegative(capacitor.esl_h)
            || !capacitor.initial_voltage_v.is_finite()
            || !capacitor.initial_current_a.is_finite()
        {
            return Err(Error::InvalidCapacitor);
        }
        let [mut a, b] = capacitor.terminals;
        if capacitor.esr_ohms > 0.0 {
            let junction = self.add_node()?;
            let id = self.next_id(first)?;
            self.elements.push(Element::Resistor {
                id,
                a,
                b: junction,
                ohms: capacitor.esr_ohms,
            });
            a = junction;
        }
        if capacitor.esl_h > 0.0 {
            let junction = self.add_node()?;
            self.add_inductance(
                [a, junction],
                capacitor.esl_h,
                capacitor.initial_current_a,
                first,
            )?;
            a = junction;
        }
        self.add_capacitance(
            [a, b],
            capacitor.capacitance_f,
            capacitor.initial_voltage_v,
            first,
        )
    }

    fn add_inductance(
        &mut self,
        [a, b]: [Node; 2],
        henries: f64,
        initial_amps: f64,
        first: ElementId,
    ) -> Result<(), Error> {
        let id = self.next_id(first)?;
        self.elements.push(Element::Inductor { id, a, b, henries });
        self.initial.inductor_amps.insert(id, initial_amps);
        Ok(())
    }

    fn add_capacitance(
        &mut self,
        [a, b]: [Node; 2],
        farads: f64,
        initial_volts: f64,
        first: ElementId,
    ) -> Result<(), Error> {
        let id = self.next_id(first)?;
        self.elements.push(Element::Capacitor { id, a, b, farads });
        self.initial.capacitor_volts.insert(id, initial_volts);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Node = Node(1);
    const B: Node = Node(2);
    const POINTS: [[f64; 3]; 2] = [[0.0, 0.0, 0.0], [0.03, 0.04, 0.0]];

    fn trace(inductance_h_per_m: f64) -> Trace<'static> {
        Trace {
            terminals: [A, B],
            centerline_m: &POINTS,
            width_m: 1e-3,
            thickness_m: 1e-3,
            resistivity_ohm_m: 2e-8,
            inductance_h_per_m,
            initial_current_a: 0.25,
        }
    }

    #[test]
    fn trace_extraction_uses_path_length_section_and_oriented_inductance_state() {
        let extracted = extract(3, 10, &[trace(4e-7)], &[], &[]).unwrap();
        assert_eq!(extracted.node_count, 4);
        assert_eq!(
            extracted.elements,
            vec![
                Element::Resistor {
                    id: 10,
                    a: A,
                    b: Node(3),
                    ohms: 0.001,
                },
                Element::Inductor {
                    id: 11,
                    a: Node(3),
                    b: B,
                    henries: 2e-8,
                },
            ]
        );
        assert_eq!(extracted.initial.inductor_amps.get(&11), Some(&0.25));
    }

    #[test]
    fn coupling_and_esr_esl_capacitor_preserve_chain_order_and_initial_states() {
        let coupling = TraceCoupling {
            terminals: [A, B],
            overlap_m: 0.02,
            capacitance_f_per_m: 3e-10,
            initial_voltage_v: -1.5,
        };
        let capacitor = Capacitor {
            terminals: [A, B],
            capacitance_f: 4e-6,
            esr_ohms: 0.2,
            esl_h: 5e-9,
            initial_voltage_v: 3.3,
            initial_current_a: -0.1,
        };
        let extracted = extract(3, 20, &[], &[coupling], &[capacitor]).unwrap();
        assert_eq!(extracted.node_count, 5);
        assert_eq!(
            extracted.elements,
            vec![
                Element::Capacitor {
                    id: 20,
                    a: A,
                    b: B,
                    farads: 6e-12
                },
                Element::Resistor {
                    id: 21,
                    a: A,
                    b: Node(3),
                    ohms: 0.2
                },
                Element::Inductor {
                    id: 22,
                    a: Node(3),
                    b: Node(4),
                    henries: 5e-9
                },
                Element::Capacitor {
                    id: 23,
                    a: Node(4),
                    b: B,
                    farads: 4e-6
                },
            ]
        );
        assert_eq!(extracted.initial.capacitor_volts.get(&20), Some(&-1.5));
        assert_eq!(extracted.initial.inductor_amps.get(&22), Some(&-0.1));
        assert_eq!(extracted.initial.capacitor_volts.get(&23), Some(&3.3));
    }

    #[test]
    fn ideal_capacitor_omits_series_elements_and_keeps_two_terminal_nodes() {
        let capacitor = Capacitor {
            terminals: [A, B],
            capacitance_f: 1e-6,
            esr_ohms: 0.0,
            esl_h: 0.0,
            initial_voltage_v: 2.0,
            initial_current_a: 0.0,
        };
        let extracted = extract(3, 7, &[], &[], &[capacitor]).unwrap();
        assert_eq!(extracted.node_count, 3);
        assert_eq!(
            extracted.elements,
            vec![Element::Capacitor {
                id: 7,
                a: A,
                b: B,
                farads: 1e-6
            }]
        );
        assert_eq!(extracted.initial.capacitor_volts.get(&7), Some(&2.0));
        assert!(extracted.initial.inductor_amps.is_empty());
    }

    #[test]
    fn skin_effect_is_bounded_by_dc_at_low_frequency_and_increases_with_frequency() {
        let trace = trace(0.0);
        let dc = 2e-8 * 0.05 / (1e-3 * 1e-3);
        let low = skin_effect_resistance_ohms(&trace, 1.0, 1.0).unwrap();
        let mid = skin_effect_resistance_ohms(&trace, 1e6, 1.0).unwrap();
        let high = skin_effect_resistance_ohms(&trace, 1e12, 1.0).unwrap();
        assert!((low - dc).abs() < dc * 1e-12);
        assert!(mid >= dc);
        assert!(high > mid);
    }

    #[test]
    fn skin_effect_rejects_nonphysical_frequency_or_permeability() {
        let trace = trace(0.0);
        assert_eq!(
            skin_effect_resistance_ohms(&trace, 0.0, 1.0),
            Err(Error::InvalidSkinEffect)
        );
        assert_eq!(
            skin_effect_resistance_ohms(&trace, 1e6, f64::NAN),
            Err(Error::InvalidSkinEffect)
        );
    }

    #[test]
    fn extraction_rejects_invalid_trace_geometry_and_material_values() {
        let mut invalid = trace(0.0);
        invalid.centerline_m = &[];
        assert_eq!(
            extract(3, 0, &[invalid], &[], &[]),
            Err(Error::InvalidTrace)
        );

        let mut invalid = trace(0.0);
        invalid.width_m = 0.0;
        assert_eq!(
            extract(3, 0, &[invalid], &[], &[]),
            Err(Error::InvalidTrace)
        );

        let mut invalid = trace(0.0);
        invalid.resistivity_ohm_m = f64::INFINITY;
        assert_eq!(
            extract(3, 0, &[invalid], &[], &[]),
            Err(Error::InvalidTrace)
        );

        let invalid = trace(-1.0);
        assert_eq!(
            extract(3, 0, &[invalid], &[], &[]),
            Err(Error::InvalidTrace)
        );
    }

    #[test]
    fn extraction_rejects_invalid_coupling_and_capacitor_parameters() {
        let mut coupling = TraceCoupling {
            terminals: [A, B],
            overlap_m: 0.02,
            capacitance_f_per_m: 3e-10,
            initial_voltage_v: 0.0,
        };
        coupling.overlap_m = 0.0;
        assert_eq!(
            extract(3, 0, &[], &[coupling], &[]),
            Err(Error::InvalidCoupling)
        );

        coupling.overlap_m = 0.02;
        coupling.initial_voltage_v = f64::NAN;
        assert_eq!(
            extract(3, 0, &[], &[coupling], &[]),
            Err(Error::InvalidCoupling)
        );

        let mut capacitor = Capacitor {
            terminals: [A, B],
            capacitance_f: 1e-6,
            esr_ohms: 0.1,
            esl_h: 0.0,
            initial_voltage_v: 0.0,
            initial_current_a: 0.0,
        };
        capacitor.capacitance_f = 0.0;
        assert_eq!(
            extract(3, 0, &[], &[], &[capacitor]),
            Err(Error::InvalidCapacitor)
        );

        capacitor.capacitance_f = 1e-6;
        capacitor.esr_ohms = -0.1;
        assert_eq!(
            extract(3, 0, &[], &[], &[capacitor]),
            Err(Error::InvalidCapacitor)
        );

        capacitor.esr_ohms = 0.1;
        capacitor.initial_current_a = f64::INFINITY;
        assert_eq!(
            extract(3, 0, &[], &[], &[capacitor]),
            Err(Error::InvalidCapacitor)
        );
    }

    #[test]
    fn extraction_reports_element_id_overflow_when_series_chain_needs_another_id() {
        let capacitor = Capacitor {
            terminals: [A, B],
            capacitance_f: 1e-6,
            esr_ohms: 0.1,
            esl_h: 1e-9,
            initial_voltage_v: 0.0,
            initial_current_a: 0.0,
        };
        assert_eq!(
            extract(3, ElementId::MAX, &[], &[], &[capacitor]),
            Err(Error::IdOverflow)
        );
    }

    #[test]
    fn separate_supply_and_return_traces_model_load_and_local_decoupling_loop() {
        let power_points = [[0.0, 0.0, 0.0], [0.1, 0.0, 0.0]];
        let return_points = [[0.0, 0.01, 0.0], [0.1, 0.01, 0.0]];
        let traces = [
            Trace {
                terminals: [Node(1), Node(2)],
                centerline_m: &power_points,
                width_m: 1e-3,
                thickness_m: 1e-3,
                resistivity_ohm_m: 1e-8,
                inductance_h_per_m: 0.0,
                initial_current_a: 0.0,
            },
            Trace {
                terminals: [Node(3), Node(0)],
                centerline_m: &return_points,
                width_m: 1e-3,
                thickness_m: 1e-3,
                resistivity_ohm_m: 1e-8,
                inductance_h_per_m: 0.0,
                initial_current_a: 0.0,
            },
        ];
        let decoupling = Capacitor {
            terminals: [Node(2), Node(3)],
            capacitance_f: 10e-6,
            esr_ohms: 0.0,
            esl_h: 0.0,
            initial_voltage_v: 5.0,
            initial_current_a: 0.0,
        };
        let extracted = extract(4, 30, &traces, &[], &[decoupling]).unwrap();
        assert_eq!(
            extracted.elements,
            vec![
                Element::Resistor {
                    id: 30,
                    a: Node(1),
                    b: Node(2),
                    ohms: 0.001
                },
                Element::Resistor {
                    id: 31,
                    a: Node(3),
                    b: Node(0),
                    ohms: 0.001
                },
                Element::Capacitor {
                    id: 32,
                    a: Node(2),
                    b: Node(3),
                    farads: 10e-6,
                },
            ]
        );
        assert_eq!(extracted.initial.capacitor_volts.get(&32), Some(&5.0));
    }
}
