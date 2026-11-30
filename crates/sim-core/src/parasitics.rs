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
