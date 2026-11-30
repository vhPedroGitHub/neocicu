//! Experimental nonlinear DC diode/BJT/MOSFET slice; not a complete T-302 solver.
//!
//! This additive API supports ideal resistors, independent voltage sources,
//! zero-series-resistance Shockley diodes, DC Ebers–Moll NPN/PNP BJTs, and
//! Level 1 NMOS/PMOS and classic SPICE NJF/PJF models. It does not modify
//! `dc::solve`. The solver evaluates physical device equations at every iterate
//! and limits trial control-voltage changes, not device equations.
use std::collections::{BTreeMap, BTreeSet};

use neocicu_model::kind::ComponentKind;
use neocicu_model::netlist::{ComponentRef, FlatNetlist, NetId};
use neocicu_model::{Component, ParameterValue, PinId, Unit};

/// Explicit Shockley diode parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiodeModel {
    /// Reverse saturation current in amperes; required and strictly positive.
    pub saturation_current_amps: f64,
    /// Dimensionless emission coefficient; required and strictly positive.
    pub emission_coefficient: f64,
    /// Lumped series resistance in ohms; nonnegative.
    pub series_resistance_ohms: f64,
}

/// Explicit Ebers–Moll transport-model parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EbersMollModel {
    /// Transport saturation current in amperes; required and positive.
    pub saturation_current_amps: f64,
    /// Forward common-emitter current gain; required and positive.
    pub forward_beta: f64,
    /// Reverse common-emitter current gain; required and positive.
    pub reverse_beta: f64,
    /// Forward junction emission coefficient; required and positive.
    pub forward_emission_coefficient: f64,
    /// Reverse junction emission coefficient; required and positive.
    pub reverse_emission_coefficient: f64,
}

/// Explicit Shichman–Hodges Level 1 MOSFET channel parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MosfetLevel1Model {
    /// Signed threshold voltage; PMOS enhancement models use negative VTO.
    pub threshold_voltage: f64,
    /// Process transconductance parameter in amperes per volt squared.
    pub kp_amps_per_volt_squared: f64,
    /// Channel width in meters.
    pub width_meters: f64,
    /// Channel length in meters.
    pub length_meters: f64,
    /// Channel-length modulation in inverse volts; zero disables it.
    pub lambda_per_volt: f64,
}

/// Classic SPICE square-law JFET parameters (canonical SPICE BETA convention,
/// equivalent to the ngspice Parker–Skellern model only at fixed `B = 1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JfetLevel1Model {
    /// Threshold voltage: typically negative for NJF and positive for PJF.
    pub threshold_voltage: f64,
    /// Classic SPICE BETA in A/V²; saturation has no one-half factor.
    pub beta_amps_per_volt_squared: f64,
    /// Channel modulation in 1/V, required explicitly and nonnegative.
    pub lambda_per_volt: f64,
    /// Saturation current for each gate PN junction in amperes.
    pub gate_saturation_current_amps: f64,
    /// Emission coefficient for both gate PN junctions.
    pub gate_emission_coefficient: f64,
}

/// One device with explicit physical terminal bindings.
#[derive(Debug, Clone, PartialEq)]
pub enum Device {
    Resistor {
        id: ComponentRef,
        positive: NetId,
        negative: NetId,
        resistance_ohms: f64,
    },
    VoltageSource {
        id: ComponentRef,
        positive: NetId,
        negative: NetId,
        voltage: f64,
    },
    CurrentSource {
        id: ComponentRef,
        positive: NetId,
        negative: NetId,
        amperes: f64,
    },
    Diode {
        id: ComponentRef,
        anode: NetId,
        cathode: NetId,
        model: DiodeModel,
    },
    BjtNpn {
        id: ComponentRef,
        collector: NetId,
        base: NetId,
        emitter: NetId,
        model: EbersMollModel,
    },
    BjtPnp {
        id: ComponentRef,
        collector: NetId,
        base: NetId,
        emitter: NetId,
        model: EbersMollModel,
    },
    MosfetN {
        id: ComponentRef,
        drain: NetId,
        gate: NetId,
        source: NetId,
        body: NetId,
        model: MosfetLevel1Model,
    },
    MosfetP {
        id: ComponentRef,
        drain: NetId,
        gate: NetId,
        source: NetId,
        body: NetId,
        model: MosfetLevel1Model,
    },
    JfetN {
        id: ComponentRef,
        drain: NetId,
        gate: NetId,
        source: NetId,
        model: JfetLevel1Model,
    },
    JfetP {
        id: ComponentRef,
        drain: NetId,
        gate: NetId,
        source: NetId,
        model: JfetLevel1Model,
    },
}

/// Caller-declared terminal roles for one flattened component instance.
/// Pin IDs are explicit; schematic pin order and names never imply roles.
#[derive(Debug, Clone, PartialEq)]
pub enum FlatDeviceBinding {
    Resistor {
        positive: PinId,
        negative: PinId,
    },
    VoltageSource {
        positive: PinId,
        negative: PinId,
    },
    CurrentSource {
        positive: PinId,
        negative: PinId,
    },
    Diode {
        anode: PinId,
        cathode: PinId,
        model: DiodeModel,
    },
    BjtNpn {
        collector: PinId,
        base: PinId,
        emitter: PinId,
        model: EbersMollModel,
    },
    BjtPnp {
        collector: PinId,
        base: PinId,
        emitter: PinId,
        model: EbersMollModel,
    },
    MosfetN {
        drain: PinId,
        gate: PinId,
        source: PinId,
        body: PinId,
        model: MosfetLevel1Model,
    },
    MosfetP {
        drain: PinId,
        gate: PinId,
        source: PinId,
        body: PinId,
        model: MosfetLevel1Model,
    },
    /// Explicit JFET declaration for designs whose model schema has no JFET
    /// component kind; only `ComponentKind::Other` is accepted for these.
    JfetN {
        drain: PinId,
        gate: PinId,
        source: PinId,
        model: JfetLevel1Model,
    },
    JfetP {
        drain: PinId,
        gate: PinId,
        source: PinId,
        model: JfetLevel1Model,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum FlatAdapterError {
    MissingBinding(ComponentRef),
    ExtraneousBinding(ComponentRef),
    KindMismatch {
        component: ComponentRef,
        kind: ComponentKind,
    },
    UnsupportedKind {
        component: ComponentRef,
        kind: ComponentKind,
    },
    DuplicateRolePin {
        component: ComponentRef,
        pin: PinId,
    },
    UnknownPin {
        component: ComponentRef,
        pin: PinId,
    },
    UnconnectedPin {
        component: ComponentRef,
        pin: PinId,
    },
    UnboundPin {
        component: ComponentRef,
        pin: PinId,
    },
    MissingParameter {
        component: ComponentRef,
        name: &'static str,
    },
    DuplicateParameter {
        component: ComponentRef,
        name: &'static str,
    },
    InvalidParameter {
        component: ComponentRef,
        name: &'static str,
    },
    UnsupportedParameter {
        component: ComponentRef,
        name: String,
    },
}

/// Convert a flattened design to the nonlinear solver's explicit SI device
/// list. `bindings` must contain exactly one caller-supplied role declaration
/// per flattened instance. R/V/I values come only from typed parameters
/// `resistance`/`voltage`/`current` with Ohm/Volt/Ampere units; legacy `value`
/// strings are never parsed or used as fallbacks.
pub fn adapt_flatnetlist(
    flat: &FlatNetlist<'_>,
    bindings: &BTreeMap<ComponentRef, FlatDeviceBinding>,
) -> Result<Vec<Device>, FlatAdapterError> {
    for component in bindings.keys() {
        if !flat.components().contains_key(component) {
            return Err(FlatAdapterError::ExtraneousBinding(component.clone()));
        }
    }
    let mut devices = Vec::with_capacity(flat.components().len());
    for (component_ref, component) in flat.components() {
        if !adapter_supports_kind(component.kind) {
            return Err(FlatAdapterError::UnsupportedKind {
                component: component_ref.clone(),
                kind: component.kind,
            });
        }
        let binding = bindings
            .get(component_ref)
            .ok_or_else(|| FlatAdapterError::MissingBinding(component_ref.clone()))?;
        if !binding_matches_kind(binding, component.kind) {
            if matches!(
                binding,
                FlatDeviceBinding::JfetN { .. } | FlatDeviceBinding::JfetP { .. }
            ) && component.kind != ComponentKind::Other
            {
                return Err(FlatAdapterError::KindMismatch {
                    component: component_ref.clone(),
                    kind: component.kind,
                });
            }
            return Err(FlatAdapterError::KindMismatch {
                component: component_ref.clone(),
                kind: component.kind,
            });
        }
        validate_binding_pins(flat, component_ref, component, binding)?;
        let id = component_ref.clone();
        let device = match binding {
            FlatDeviceBinding::Resistor { positive, negative } => {
                reject_extra_parameters(component_ref, component, "resistance")?;
                Device::Resistor {
                    id,
                    positive: bound_net(flat, component_ref, positive)?,
                    negative: bound_net(flat, component_ref, negative)?,
                    resistance_ohms: typed_parameter(
                        component_ref,
                        component,
                        "resistance",
                        &Unit::Ohm,
                    )?,
                }
            }
            FlatDeviceBinding::VoltageSource { positive, negative } => {
                reject_extra_parameters(component_ref, component, "voltage")?;
                Device::VoltageSource {
                    id,
                    positive: bound_net(flat, component_ref, positive)?,
                    negative: bound_net(flat, component_ref, negative)?,
                    voltage: typed_parameter(component_ref, component, "voltage", &Unit::Volt)?,
                }
            }
            FlatDeviceBinding::CurrentSource { positive, negative } => {
                reject_extra_parameters(component_ref, component, "current")?;
                Device::CurrentSource {
                    id,
                    positive: bound_net(flat, component_ref, positive)?,
                    negative: bound_net(flat, component_ref, negative)?,
                    amperes: typed_parameter(component_ref, component, "current", &Unit::Ampere)?,
                }
            }
            FlatDeviceBinding::Diode {
                anode,
                cathode,
                model,
            } => {
                reject_model_parameters(component_ref, component)?;
                Device::Diode {
                    id,
                    anode: bound_net(flat, component_ref, anode)?,
                    cathode: bound_net(flat, component_ref, cathode)?,
                    model: *model,
                }
            }
            FlatDeviceBinding::BjtNpn {
                collector,
                base,
                emitter,
                model,
            } => {
                reject_model_parameters(component_ref, component)?;
                Device::BjtNpn {
                    id,
                    collector: bound_net(flat, component_ref, collector)?,
                    base: bound_net(flat, component_ref, base)?,
                    emitter: bound_net(flat, component_ref, emitter)?,
                    model: *model,
                }
            }
            FlatDeviceBinding::BjtPnp {
                collector,
                base,
                emitter,
                model,
            } => {
                reject_model_parameters(component_ref, component)?;
                Device::BjtPnp {
                    id,
                    collector: bound_net(flat, component_ref, collector)?,
                    base: bound_net(flat, component_ref, base)?,
                    emitter: bound_net(flat, component_ref, emitter)?,
                    model: *model,
                }
            }
            FlatDeviceBinding::MosfetN {
                drain,
                gate,
                source,
                body,
                model,
            } => {
                reject_model_parameters(component_ref, component)?;
                Device::MosfetN {
                    id,
                    drain: bound_net(flat, component_ref, drain)?,
                    gate: bound_net(flat, component_ref, gate)?,
                    source: bound_net(flat, component_ref, source)?,
                    body: bound_net(flat, component_ref, body)?,
                    model: *model,
                }
            }
            FlatDeviceBinding::MosfetP {
                drain,
                gate,
                source,
                body,
                model,
            } => {
                reject_model_parameters(component_ref, component)?;
                Device::MosfetP {
                    id,
                    drain: bound_net(flat, component_ref, drain)?,
                    gate: bound_net(flat, component_ref, gate)?,
                    source: bound_net(flat, component_ref, source)?,
                    body: bound_net(flat, component_ref, body)?,
                    model: *model,
                }
            }
            FlatDeviceBinding::JfetN {
                drain,
                gate,
                source,
                model,
            } => {
                reject_model_parameters(component_ref, component)?;
                Device::JfetN {
                    id,
                    drain: bound_net(flat, component_ref, drain)?,
                    gate: bound_net(flat, component_ref, gate)?,
                    source: bound_net(flat, component_ref, source)?,
                    model: *model,
                }
            }
            FlatDeviceBinding::JfetP {
                drain,
                gate,
                source,
                model,
            } => {
                reject_model_parameters(component_ref, component)?;
                Device::JfetP {
                    id,
                    drain: bound_net(flat, component_ref, drain)?,
                    gate: bound_net(flat, component_ref, gate)?,
                    source: bound_net(flat, component_ref, source)?,
                    model: *model,
                }
            }
        };
        devices.push(device);
    }
    Ok(devices)
}

fn adapter_supports_kind(kind: ComponentKind) -> bool {
    match kind {
        ComponentKind::Resistor
        | ComponentKind::VoltageSource
        | ComponentKind::CurrentSource
        | ComponentKind::Diode
        | ComponentKind::BjtNpn
        | ComponentKind::BjtPnp
        | ComponentKind::MosfetN
        | ComponentKind::MosfetP
        | ComponentKind::Other => true,
        _ => false, // Future model kinds require an explicit adapter implementation.
    }
}

fn binding_matches_kind(binding: &FlatDeviceBinding, kind: ComponentKind) -> bool {
    match binding {
        FlatDeviceBinding::Resistor { .. } => kind == ComponentKind::Resistor,
        FlatDeviceBinding::VoltageSource { .. } => kind == ComponentKind::VoltageSource,
        FlatDeviceBinding::CurrentSource { .. } => kind == ComponentKind::CurrentSource,
        FlatDeviceBinding::Diode { .. } => kind == ComponentKind::Diode,
        FlatDeviceBinding::BjtNpn { .. } => kind == ComponentKind::BjtNpn,
        FlatDeviceBinding::BjtPnp { .. } => kind == ComponentKind::BjtPnp,
        FlatDeviceBinding::MosfetN { .. } => kind == ComponentKind::MosfetN,
        FlatDeviceBinding::MosfetP { .. } => kind == ComponentKind::MosfetP,
        FlatDeviceBinding::JfetN { .. } | FlatDeviceBinding::JfetP { .. } => {
            kind == ComponentKind::Other
        }
    }
}

fn binding_role_pins(binding: &FlatDeviceBinding) -> Vec<&PinId> {
    match binding {
        FlatDeviceBinding::Resistor { positive, negative }
        | FlatDeviceBinding::VoltageSource { positive, negative }
        | FlatDeviceBinding::CurrentSource { positive, negative } => vec![positive, negative],
        FlatDeviceBinding::Diode { anode, cathode, .. } => vec![anode, cathode],
        FlatDeviceBinding::BjtNpn {
            collector,
            base,
            emitter,
            ..
        }
        | FlatDeviceBinding::BjtPnp {
            collector,
            base,
            emitter,
            ..
        } => vec![collector, base, emitter],
        FlatDeviceBinding::MosfetN {
            drain,
            gate,
            source,
            body,
            ..
        }
        | FlatDeviceBinding::MosfetP {
            drain,
            gate,
            source,
            body,
            ..
        } => vec![drain, gate, source, body],
        FlatDeviceBinding::JfetN {
            drain,
            gate,
            source,
            ..
        }
        | FlatDeviceBinding::JfetP {
            drain,
            gate,
            source,
            ..
        } => vec![drain, gate, source],
    }
}

fn validate_binding_pins(
    flat: &FlatNetlist<'_>,
    component_ref: &ComponentRef,
    component: &Component,
    binding: &FlatDeviceBinding,
) -> Result<(), FlatAdapterError> {
    let roles = binding_role_pins(binding);
    let mut seen = BTreeSet::new();
    for pin in &roles {
        if !seen.insert((*pin).clone()) {
            return Err(FlatAdapterError::DuplicateRolePin {
                component: component_ref.clone(),
                pin: (*pin).clone(),
            });
        }
        if !component.pins.iter().any(|declared| declared.id == **pin) {
            return Err(FlatAdapterError::UnknownPin {
                component: component_ref.clone(),
                pin: (*pin).clone(),
            });
        }
    }
    for declared in &component.pins {
        if !seen.contains(&declared.id) {
            return Err(FlatAdapterError::UnboundPin {
                component: component_ref.clone(),
                pin: declared.id.clone(),
            });
        }
    }
    for pin in roles {
        if flat.net_for_pin(component_ref, pin).is_none() {
            return Err(FlatAdapterError::UnconnectedPin {
                component: component_ref.clone(),
                pin: pin.clone(),
            });
        }
    }
    Ok(())
}

fn bound_net(
    flat: &FlatNetlist<'_>,
    component: &ComponentRef,
    pin: &PinId,
) -> Result<NetId, FlatAdapterError> {
    flat.net_for_pin(component, pin)
        .cloned()
        .ok_or_else(|| FlatAdapterError::UnconnectedPin {
            component: component.clone(),
            pin: pin.clone(),
        })
}

fn typed_parameter(
    component_ref: &ComponentRef,
    component: &Component,
    name: &'static str,
    unit: &Unit,
) -> Result<f64, FlatAdapterError> {
    let mut matches = component
        .parameters
        .iter()
        .filter(|parameter| parameter.name == name);
    let parameter = matches
        .next()
        .ok_or_else(|| FlatAdapterError::MissingParameter {
            component: component_ref.clone(),
            name,
        })?;
    if matches.next().is_some() {
        return Err(FlatAdapterError::DuplicateParameter {
            component: component_ref.clone(),
            name,
        });
    }
    if &parameter.unit != unit {
        return Err(FlatAdapterError::InvalidParameter {
            component: component_ref.clone(),
            name,
        });
    }
    match &parameter.value {
        ParameterValue::Number(value) if value.is_finite() => Ok(*value),
        ParameterValue::Integer(value) => Ok(*value as f64),
        _ => Err(FlatAdapterError::InvalidParameter {
            component: component_ref.clone(),
            name,
        }),
    }
}

fn reject_extra_parameters(
    component_ref: &ComponentRef,
    component: &Component,
    expected_name: &'static str,
) -> Result<(), FlatAdapterError> {
    for parameter in &component.parameters {
        if parameter.name != expected_name {
            return Err(FlatAdapterError::UnsupportedParameter {
                component: component_ref.clone(),
                name: parameter.name.clone(),
            });
        }
    }
    Ok(())
}

fn reject_model_parameters(
    component_ref: &ComponentRef,
    component: &Component,
) -> Result<(), FlatAdapterError> {
    if let Some(parameter) = component.parameters.first() {
        return Err(FlatAdapterError::UnsupportedParameter {
            component: component_ref.clone(),
            name: parameter.name.clone(),
        });
    }
    Ok(())
}

/// Solver tolerances in SI units. Residual and update criteria are both
/// required; each criterion is `abstol + reltol * max(|old|, |new|)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub max_iterations: usize,
    pub reltol: f64,
    pub v_abstol: f64,
    pub i_abstol: f64,
    /// Maximum magnitude of any PN-junction or MOSFET control-voltage change per trial.
    pub max_junction_step_volts: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_iterations: 100,
            reltol: 1e-3,
            v_abstol: 1e-6,
            i_abstol: 1e-12,
            max_junction_step_volts: 0.2,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostics {
    pub iterations: usize,
    pub max_kcl_residual_amps: f64,
    pub ground_kcl_residual_amps: f64,
    pub max_voltage_residual_volts: f64,
    pub max_voltage_update_volts: f64,
    pub max_current_update_amps: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub node_voltages: BTreeMap<NetId, f64>,
    /// Current from positive to negative for resistors and sources, and anode
    /// to cathode for diodes.
    pub branch_currents: BTreeMap<ComponentRef, f64>,
    pub bjt_terminal_currents: BTreeMap<ComponentRef, BjtTerminalCurrents>,
    pub mosfet_terminal_currents: BTreeMap<ComponentRef, MosfetTerminalCurrents>,
    pub jfet_terminal_currents: BTreeMap<ComponentRef, JfetTerminalCurrents>,
    pub diagnostics: Diagnostics,
}

/// Geometric schedule for positive aid conductances (siemens).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConductanceSchedule {
    pub start_siemens: f64,
    pub end_siemens: f64,
    /// Number of scheduled solves, including both endpoints.
    pub stages: usize,
}

/// Linear schedule for multiplying independent-source values from zero to one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SourceSchedule {
    pub start_factor: f64,
    pub stages: usize,
}

/// Optional deterministic continuation techniques. Each is bounded and
/// independently reported; pseudo-transient conductance is not physical.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AidOptions {
    pub gmin: Option<ConductanceSchedule>,
    pub source_stepping: Option<SourceSchedule>,
    pub pseudo_transient: Option<ConductanceSchedule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AidKind {
    Gmin,
    SourceStepping,
    PseudoTransient,
    PhysicalVerification,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AidAttempt {
    pub kind: AidKind,
    /// Conductance for gmin/pseudo-transient, source multiplier for source stepping.
    pub parameter: f64,
    pub converged: bool,
    /// Residual/update diagnostics for this attempt's staged equations; the
    /// physical-verification entry has all aids removed and sources restored.
    pub diagnostics: Option<Diagnostics>,
    /// Present on the terminal failed attempt (also mirrored by AidFailure).
    pub failure: Option<NonlinearError>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AidedReport {
    /// Accepted only after a fresh solve of original equations with all sources
    /// full-scale and all aid terms removed.
    pub operating_point: Report,
    pub attempts: Vec<AidAttempt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AidFailure {
    pub last_error: NonlinearError,
    pub attempts: Vec<AidAttempt>,
}

/// BJT terminal currents are positive into the transistor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BjtTerminalCurrents {
    pub collector_amps: f64,
    pub base_amps: f64,
    pub emitter_amps: f64,
}

/// MOSFET terminal currents are positive into the device. Level 1 has
/// zero gate and body currents because gate leakage and body junctions are
/// outside this channel-only model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MosfetTerminalCurrents {
    pub drain_amps: f64,
    pub gate_amps: f64,
    pub source_amps: f64,
    pub body_amps: f64,
}

/// JFET terminal currents are positive into the device. Junction currents are
/// separately reported as currents into the gate from source/drain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JfetTerminalCurrents {
    pub drain_amps: f64,
    pub gate_amps: f64,
    pub source_amps: f64,
    pub gate_source_junction_amps: f64,
    pub gate_drain_junction_amps: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NonlinearError {
    MissingGround,
    InvalidConfig {
        field: &'static str,
    },
    InvalidModel {
        component: ComponentRef,
        field: &'static str,
    },
    Singular {
        column: usize,
    },
    NonFinite,
    NoConvergence {
        diagnostics: Diagnostics,
    },
}

const VT: f64 = 0.025_864_925_786_328_753;

/// Solve using deterministic Newton iteration with junction-aware trial
/// limiting and bounded residual backtracking. Every convergence check
/// evaluates the original physical equations.
pub fn solve(devices: &[Device], options: Options) -> Result<Report, NonlinearError> {
    solve_internal(devices, options, 0.0, 1.0, 0.0, None)
}

/// Solve with deterministic gmin/source/pseudo-transient homotopies. Source
/// stepping scales both independent voltage and current sources. Every
/// continuation-stage solution is only a seed; final acceptance always comes
/// from an aid-free solve of the original full-source equations.
pub fn solve_with_aids(
    devices: &[Device],
    options: Options,
    aids: AidOptions,
) -> Result<AidedReport, AidFailure> {
    if let Err(error) = validate_aid_options(aids) {
        return Err(AidFailure {
            last_error: error,
            attempts: Vec::new(),
        });
    }
    let mut attempts = Vec::new();
    let mut seed: Option<Report> = None;
    if let Some(schedule) = aids.gmin {
        for stage in 0..schedule.stages {
            let conductance = geometric_stage(schedule, stage);
            match solve_internal(devices, options, conductance, 1.0, 0.0, seed.as_ref()) {
                Ok(report) => {
                    attempts.push(successful_attempt(AidKind::Gmin, conductance, &report));
                    seed = Some(report);
                }
                Err(error) => {
                    attempts.push(failed_attempt(AidKind::Gmin, conductance, &error));
                    return Err(AidFailure {
                        last_error: error,
                        attempts,
                    });
                }
            }
        }
    }
    if let Some(schedule) = aids.source_stepping {
        for stage in 0..schedule.stages {
            let fraction = stage as f64 / (schedule.stages - 1) as f64;
            let factor = schedule.start_factor + (1.0 - schedule.start_factor) * fraction;
            match solve_internal(devices, options, 0.0, factor, 0.0, seed.as_ref()) {
                Ok(report) => {
                    attempts.push(successful_attempt(AidKind::SourceStepping, factor, &report));
                    seed = Some(report);
                }
                Err(error) => {
                    attempts.push(failed_attempt(AidKind::SourceStepping, factor, &error));
                    return Err(AidFailure {
                        last_error: error,
                        attempts,
                    });
                }
            }
        }
    }
    if let Some(schedule) = aids.pseudo_transient {
        for stage in 0..schedule.stages {
            let conductance = geometric_stage(schedule, stage);
            let reference = seed.as_ref();
            match solve_internal(devices, options, 0.0, 1.0, conductance, reference) {
                Ok(report) => {
                    attempts.push(successful_attempt(
                        AidKind::PseudoTransient,
                        conductance,
                        &report,
                    ));
                    seed = Some(report);
                }
                Err(error) => {
                    attempts.push(failed_attempt(
                        AidKind::PseudoTransient,
                        conductance,
                        &error,
                    ));
                    return Err(AidFailure {
                        last_error: error,
                        attempts,
                    });
                }
            }
        }
    }
    match solve_internal(devices, options, 0.0, 1.0, 0.0, seed.as_ref()) {
        Ok(operating_point) => {
            attempts.push(successful_attempt(
                AidKind::PhysicalVerification,
                0.0,
                &operating_point,
            ));
            Ok(AidedReport {
                operating_point,
                attempts,
            })
        }
        Err(error) => {
            attempts.push(failed_attempt(AidKind::PhysicalVerification, 0.0, &error));
            Err(AidFailure {
                last_error: error,
                attempts,
            })
        }
    }
}

fn successful_attempt(kind: AidKind, parameter: f64, report: &Report) -> AidAttempt {
    AidAttempt {
        kind,
        parameter,
        converged: true,
        diagnostics: Some(report.diagnostics.clone()),
        failure: None,
    }
}

fn failed_attempt(kind: AidKind, parameter: f64, error: &NonlinearError) -> AidAttempt {
    let diagnostics = match error {
        NonlinearError::NoConvergence { diagnostics } => Some(diagnostics.clone()),
        _ => None,
    };
    AidAttempt {
        kind,
        parameter,
        converged: false,
        diagnostics,
        failure: Some(error.clone()),
    }
}

fn validate_aid_options(aids: AidOptions) -> Result<(), NonlinearError> {
    for (schedule, field) in [
        (aids.gmin, "gmin_schedule"),
        (aids.pseudo_transient, "pseudo_transient_schedule"),
    ] {
        if let Some(schedule) = schedule {
            if !schedule.start_siemens.is_finite()
                || schedule.start_siemens <= 0.0
                || !schedule.end_siemens.is_finite()
                || schedule.end_siemens <= 0.0
                || schedule.start_siemens <= schedule.end_siemens
                || schedule.stages < 2
                || schedule.stages > 128
            {
                return Err(NonlinearError::InvalidConfig { field });
            }
        }
    }
    if let Some(schedule) = aids.source_stepping {
        if !schedule.start_factor.is_finite()
            || !(0.0..1.0).contains(&schedule.start_factor)
            || schedule.stages < 2
            || schedule.stages > 128
        {
            return Err(NonlinearError::InvalidConfig {
                field: "source_stepping_schedule",
            });
        }
    }
    Ok(())
}

fn geometric_stage(schedule: ConductanceSchedule, stage: usize) -> f64 {
    let fraction = stage as f64 / (schedule.stages - 1) as f64;
    (schedule.start_siemens.ln()
        + (schedule.end_siemens.ln() - schedule.start_siemens.ln()) * fraction)
        .exp()
}

struct Linearization {
    jacobian: Vec<Vec<f64>>,
    residual: Vec<f64>,
    ground_kcl: f64,
    residual_limits: Vec<f64>,
    ground_limit: f64,
    branch_currents: BTreeMap<ComponentRef, f64>,
    bjt_terminal_currents: BTreeMap<ComponentRef, BjtTerminalCurrents>,
    mosfet_terminal_currents: BTreeMap<ComponentRef, MosfetTerminalCurrents>,
    jfet_terminal_currents: BTreeMap<ComponentRef, JfetTerminalCurrents>,
}

impl Linearization {
    fn residual_norm(&self, scale: &Self) -> f64 {
        self.residual
            .iter()
            .zip(&scale.residual_limits)
            .map(|(residual, limit)| residual.abs() / limit)
            .fold(self.ground_kcl.abs() / scale.ground_limit, f64::max)
    }
}

fn damped_trial(
    evaluate: impl Fn(&[f64]) -> Result<Linearization, NonlinearError>,
    initial: &Linearization,
    x: &[f64],
    correction: &[f64],
    mut scale: f64,
) -> Result<(Vec<f64>, Linearization), NonlinearError> {
    const MAX_HALVINGS: usize = 8;
    let initial_norm = initial.residual_norm(initial);
    let mut first_finite = None;
    for _ in 0..=MAX_HALVINGS {
        let trial: Vec<_> = x
            .iter()
            .zip(correction)
            .map(|(&value, &step)| value + scale * step)
            .collect();
        match evaluate(&trial) {
            Ok(linearization) => {
                // Hold the row weights fixed when comparing trial residuals.
                if linearization.residual_norm(initial) <= initial_norm {
                    return Ok((trial, linearization));
                }
                if first_finite.is_none() {
                    first_finite = Some((trial, linearization));
                }
            }
            Err(NonlinearError::NonFinite) => {}
            Err(error) => return Err(error),
        }
        scale *= 0.5;
    }
    // A limited Newton step can temporarily increase the merit function
    // while crossing a device region. Retain the first finite candidate
    // when the bounded search finds no residual-decreasing step.
    first_finite.ok_or(NonlinearError::NonFinite)
}

fn solve_internal(
    devices: &[Device],
    options: Options,
    gmin_siemens: f64,
    source_factor: f64,
    pseudo_siemens: f64,
    initial: Option<&Report>,
) -> Result<Report, NonlinearError> {
    validate_options(options)?;
    let mut nets = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for device in devices {
        let (id, p, m) = terminals(device);
        if !ids.insert(id.clone()) {
            return Err(NonlinearError::InvalidModel {
                component: id.clone(),
                field: "duplicate_component_id",
            });
        }
        nets.insert(p.clone());
        nets.insert(m.clone());
        if let Device::BjtNpn { base, .. } | Device::BjtPnp { base, .. } = device {
            nets.insert(base.clone());
        }
        if let Device::MosfetN {
            gate, source, body, ..
        }
        | Device::MosfetP {
            gate, source, body, ..
        } = device
        {
            nets.insert(gate.clone());
            nets.insert(source.clone());
            nets.insert(body.clone());
        }
        if let Device::JfetN { gate, source, .. } | Device::JfetP { gate, source, .. } = device {
            nets.insert(gate.clone());
            nets.insert(source.clone());
        }
        match device {
            Device::Resistor {
                resistance_ohms, ..
            } if !resistance_ohms.is_finite() || *resistance_ohms <= 0.0 => {
                return Err(model_error(id, "resistance_ohms"));
            }
            Device::VoltageSource { voltage, .. } if !voltage.is_finite() => {
                return Err(model_error(id, "voltage"));
            }
            Device::CurrentSource { amperes, .. } if !amperes.is_finite() => {
                return Err(model_error(id, "amperes"));
            }
            Device::Diode { model, .. } => {
                if !model.saturation_current_amps.is_finite()
                    || model.saturation_current_amps <= 0.0
                {
                    return Err(model_error(id, "saturation_current_amps"));
                }
                if !model.emission_coefficient.is_finite() || model.emission_coefficient <= 0.0 {
                    return Err(model_error(id, "emission_coefficient"));
                }
                if !model.series_resistance_ohms.is_finite() || model.series_resistance_ohms < 0.0 {
                    return Err(model_error(id, "series_resistance_ohms"));
                }
            }
            Device::BjtNpn { model, .. } | Device::BjtPnp { model, .. } => {
                if !model.saturation_current_amps.is_finite()
                    || model.saturation_current_amps <= 0.0
                {
                    return Err(model_error(id, "saturation_current_amps"));
                }
                if !model.forward_beta.is_finite() || model.forward_beta <= 0.0 {
                    return Err(model_error(id, "forward_beta"));
                }
                if !model.reverse_beta.is_finite() || model.reverse_beta <= 0.0 {
                    return Err(model_error(id, "reverse_beta"));
                }
                if !model.forward_emission_coefficient.is_finite()
                    || model.forward_emission_coefficient <= 0.0
                {
                    return Err(model_error(id, "forward_emission_coefficient"));
                }
                if !model.reverse_emission_coefficient.is_finite()
                    || model.reverse_emission_coefficient <= 0.0
                {
                    return Err(model_error(id, "reverse_emission_coefficient"));
                }
            }
            Device::MosfetN { model, .. } | Device::MosfetP { model, .. } => {
                let threshold_sign_matches_polarity = match device {
                    Device::MosfetN { .. } => model.threshold_voltage > 0.0,
                    Device::MosfetP { .. } => model.threshold_voltage < 0.0,
                    _ => false,
                };
                if !model.threshold_voltage.is_finite() || !threshold_sign_matches_polarity {
                    return Err(model_error(id, "threshold_voltage"));
                }
                if !model.kp_amps_per_volt_squared.is_finite()
                    || model.kp_amps_per_volt_squared <= 0.0
                {
                    return Err(model_error(id, "kp_amps_per_volt_squared"));
                }
                if !model.width_meters.is_finite() || model.width_meters <= 0.0 {
                    return Err(model_error(id, "width_meters"));
                }
                if !model.length_meters.is_finite() || model.length_meters <= 0.0 {
                    return Err(model_error(id, "length_meters"));
                }
                if !model.lambda_per_volt.is_finite() || model.lambda_per_volt < 0.0 {
                    return Err(model_error(id, "lambda_per_volt"));
                }
            }
            Device::JfetN { model, .. } | Device::JfetP { model, .. } => {
                let threshold_sign_matches_polarity = match device {
                    Device::JfetN { .. } => model.threshold_voltage < 0.0,
                    Device::JfetP { .. } => model.threshold_voltage > 0.0,
                    _ => false,
                };
                if !model.threshold_voltage.is_finite() || !threshold_sign_matches_polarity {
                    return Err(model_error(id, "threshold_voltage"));
                }
                if !model.beta_amps_per_volt_squared.is_finite()
                    || model.beta_amps_per_volt_squared <= 0.0
                {
                    return Err(model_error(id, "beta_amps_per_volt_squared"));
                }
                if !model.lambda_per_volt.is_finite() || model.lambda_per_volt < 0.0 {
                    return Err(model_error(id, "lambda_per_volt"));
                }
                if !model.gate_saturation_current_amps.is_finite()
                    || model.gate_saturation_current_amps <= 0.0
                {
                    return Err(model_error(id, "gate_saturation_current_amps"));
                }
                if !model.gate_emission_coefficient.is_finite()
                    || model.gate_emission_coefficient <= 0.0
                {
                    return Err(model_error(id, "gate_emission_coefficient"));
                }
            }
            _ => {}
        }
    }
    if !nets.contains(&NetId::Ground) {
        return Err(NonlinearError::MissingGround);
    }
    let mut ordered_devices: Vec<_> = devices.iter().collect();
    ordered_devices.sort_by(|left, right| terminals(left).0.cmp(terminals(right).0));
    let nodes: Vec<_> = nets.into_iter().filter(|n| *n != NetId::Ground).collect();
    let node_ix: BTreeMap<_, _> = nodes
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, n)| (n, i))
        .collect();
    let sources: Vec<_> = ordered_devices
        .iter()
        .filter_map(|d| match d {
            Device::VoltageSource { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    let src_ix: BTreeMap<_, _> = sources
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, id)| (id, nodes.len() + i))
        .collect();
    let dim = nodes.len() + sources.len();
    let mut x = vec![0.0; dim];
    if let Some(initial) = initial {
        for (index, node) in nodes.iter().enumerate() {
            x[index] = initial.node_voltages.get(node).copied().unwrap_or(0.0);
        }
        for (index, source) in sources.iter().enumerate() {
            x[nodes.len() + index] = initial.branch_currents.get(source).copied().unwrap_or(0.0);
        }
    }
    let evaluate = |x: &[f64]| {
        if x.iter().any(|value| !value.is_finite()) {
            return Err(NonlinearError::NonFinite);
        }
        let mut jacobian = vec![vec![0.0; dim]; dim];
        let mut residual = vec![0.0; dim];
        let mut ground_kcl = 0.0;
        let mut kcl_in = vec![0.0; nodes.len()];
        let mut kcl_out = vec![0.0; nodes.len()];
        let mut ground_in = 0.0;
        let mut ground_out = 0.0;
        let mut voltage_scales = vec![0.0; sources.len()];
        let mut branch_currents = BTreeMap::new();
        let mut bjt_terminal_currents = BTreeMap::new();
        let mut mosfet_terminal_currents = BTreeMap::new();
        let mut jfet_terminal_currents = BTreeMap::new();
        for device in &ordered_devices {
            let (id, p, m) = terminals(device);
            let (pi, mi) = (node_ix.get(p).copied(), node_ix.get(m).copied());
            let vp = pi.map_or(0.0, |i| x[i]);
            let vm = mi.map_or(0.0, |i| x[i]);
            match device {
                Device::Resistor {
                    resistance_ohms, ..
                } => {
                    let current = (vp - vm) / resistance_ohms;
                    branch_currents.insert(id.clone(), current);
                    stamp_branch(
                        &mut jacobian,
                        &mut residual,
                        pi,
                        mi,
                        current,
                        1.0 / resistance_ohms,
                    );
                    add_kcl_scale(
                        &mut kcl_in,
                        &mut kcl_out,
                        &mut ground_in,
                        &mut ground_out,
                        pi,
                        mi,
                        current,
                    );
                    add_ground_kcl(&mut ground_kcl, p, m, current);
                }
                Device::Diode { model, .. } => {
                    let (current, conductance) = evaluate_diode(model, vp - vm)?;
                    branch_currents.insert(id.clone(), current);
                    stamp_branch(&mut jacobian, &mut residual, pi, mi, current, conductance);
                    add_kcl_scale(
                        &mut kcl_in,
                        &mut kcl_out,
                        &mut ground_in,
                        &mut ground_out,
                        pi,
                        mi,
                        current,
                    );
                    add_ground_kcl(&mut ground_kcl, p, m, current);
                }
                Device::BjtNpn { base, model, .. } | Device::BjtPnp { base, model, .. } => {
                    let bi = node_ix.get(base).copied();
                    let vb = bi.map_or(0.0, |i| x[i]);
                    let (currents, derivatives) =
                        evaluate_bjt(model, matches!(device, Device::BjtPnp { .. }), vp, vb, vm)?;
                    let terminal_indices = [pi, bi, mi];
                    for terminal in 0..3 {
                        let current = currents[terminal];
                        if let Some(row) = terminal_indices[terminal] {
                            residual[row] += current;
                            for control in 0..3 {
                                if let Some(column) = terminal_indices[control] {
                                    jacobian[row][column] += derivatives[terminal][control];
                                }
                            }
                        } else {
                            ground_kcl += current;
                        }
                        add_terminal_kcl_scale(
                            &mut kcl_in,
                            &mut kcl_out,
                            &mut ground_in,
                            &mut ground_out,
                            terminal_indices[terminal],
                            current,
                        );
                    }
                    bjt_terminal_currents.insert(
                        id.clone(),
                        BjtTerminalCurrents {
                            collector_amps: currents[0],
                            base_amps: currents[1],
                            emitter_amps: currents[2],
                        },
                    );
                }
                Device::MosfetN {
                    gate, body, model, ..
                }
                | Device::MosfetP {
                    gate, body, model, ..
                } => {
                    let gi = node_ix.get(gate).copied();
                    let bi = node_ix.get(body).copied();
                    let vg = gi.map_or(0.0, |i| x[i]);
                    let vb = bi.map_or(0.0, |i| x[i]);
                    let (currents, derivatives) = evaluate_mosfet(
                        model,
                        matches!(device, Device::MosfetP { .. }),
                        vp,
                        vg,
                        vm,
                        vb,
                    )?;
                    let terminal_indices = [pi, gi, mi, bi];
                    for terminal in 0..4 {
                        let current = currents[terminal];
                        if let Some(row) = terminal_indices[terminal] {
                            residual[row] += current;
                            for control in 0..4 {
                                if let Some(column) = terminal_indices[control] {
                                    jacobian[row][column] += derivatives[terminal][control];
                                }
                            }
                        } else {
                            ground_kcl += current;
                        }
                        add_terminal_kcl_scale(
                            &mut kcl_in,
                            &mut kcl_out,
                            &mut ground_in,
                            &mut ground_out,
                            terminal_indices[terminal],
                            current,
                        );
                    }
                    mosfet_terminal_currents.insert(
                        id.clone(),
                        MosfetTerminalCurrents {
                            drain_amps: currents[0],
                            gate_amps: currents[1],
                            source_amps: currents[2],
                            body_amps: currents[3],
                        },
                    );
                }
                Device::JfetN { gate, model, .. } | Device::JfetP { gate, model, .. } => {
                    let gi = node_ix.get(gate).copied();
                    let vg = gi.map_or(0.0, |i| x[i]);
                    let (currents, derivatives, igs, igd) =
                        evaluate_jfet(model, matches!(device, Device::JfetP { .. }), vp, vg, vm)?;
                    let terminal_indices = [pi, gi, mi];
                    for terminal in 0..3 {
                        let current = currents[terminal];
                        if let Some(row) = terminal_indices[terminal] {
                            residual[row] += current;
                            for control in 0..3 {
                                if let Some(column) = terminal_indices[control] {
                                    jacobian[row][column] += derivatives[terminal][control];
                                }
                            }
                        } else {
                            ground_kcl += current;
                        }
                        add_terminal_kcl_scale(
                            &mut kcl_in,
                            &mut kcl_out,
                            &mut ground_in,
                            &mut ground_out,
                            terminal_indices[terminal],
                            current,
                        );
                    }
                    jfet_terminal_currents.insert(
                        id.clone(),
                        JfetTerminalCurrents {
                            drain_amps: currents[0],
                            gate_amps: currents[1],
                            source_amps: currents[2],
                            gate_source_junction_amps: igs,
                            gate_drain_junction_amps: igd,
                        },
                    );
                }
                Device::VoltageSource { voltage, .. } => {
                    let k = src_ix[id];
                    let current = x[k];
                    branch_currents.insert(id.clone(), current);
                    stamp_branch(&mut jacobian, &mut residual, pi, mi, current, 0.0);
                    add_kcl_scale(
                        &mut kcl_in,
                        &mut kcl_out,
                        &mut ground_in,
                        &mut ground_out,
                        pi,
                        mi,
                        current,
                    );
                    if pi.is_none() {
                        ground_kcl += current;
                    }
                    if mi.is_none() {
                        ground_kcl -= current;
                    }
                    if let Some(i) = pi {
                        jacobian[i][k] += 1.0;
                        jacobian[k][i] += 1.0;
                    }
                    if let Some(i) = mi {
                        jacobian[i][k] -= 1.0;
                        jacobian[k][i] -= 1.0;
                    }
                    let staged_voltage = voltage * source_factor;
                    residual[k] += vp - vm - staged_voltage;
                    voltage_scales[k - nodes.len()] =
                        vp.abs().max(vm.abs()).max(staged_voltage.abs());
                }
                Device::CurrentSource { amperes, .. } => {
                    let current = amperes * source_factor;
                    if !current.is_finite() {
                        return Err(NonlinearError::NonFinite);
                    }
                    branch_currents.insert(id.clone(), current);
                    stamp_branch(&mut jacobian, &mut residual, pi, mi, current, 0.0);
                    add_kcl_scale(
                        &mut kcl_in,
                        &mut kcl_out,
                        &mut ground_in,
                        &mut ground_out,
                        pi,
                        mi,
                        current,
                    );
                    add_ground_kcl(&mut ground_kcl, p, m, current);
                }
            }
        }
        for (index, node) in nodes.iter().enumerate() {
            let voltage = x[index];
            let reference = initial
                .and_then(|report| report.node_voltages.get(node))
                .copied()
                .unwrap_or(0.0);
            let current = gmin_siemens * voltage + pseudo_siemens * (voltage - reference);
            let conductance = gmin_siemens + pseudo_siemens;
            if !current.is_finite() || !conductance.is_finite() {
                return Err(NonlinearError::NonFinite);
            }
            residual[index] += current;
            jacobian[index][index] += conductance;
            add_terminal_kcl_scale(
                &mut kcl_in,
                &mut kcl_out,
                &mut ground_in,
                &mut ground_out,
                Some(index),
                current,
            );
            add_terminal_kcl_scale(
                &mut kcl_in,
                &mut kcl_out,
                &mut ground_in,
                &mut ground_out,
                None,
                -current,
            );
            ground_kcl -= current;
        }

        let residual_limits: Vec<_> = kcl_in
            .iter()
            .zip(kcl_out)
            .map(|(&incoming, outgoing)| options.i_abstol + options.reltol * incoming.max(outgoing))
            .chain(
                voltage_scales
                    .into_iter()
                    .map(|scale| options.v_abstol + options.reltol * scale),
            )
            .collect();
        let ground_limit = options.i_abstol + options.reltol * ground_in.max(ground_out);
        if !ground_kcl.is_finite()
            || !ground_limit.is_finite()
            || residual.iter().any(|value| !value.is_finite())
            || residual_limits.iter().any(|limit| !limit.is_finite())
        {
            return Err(NonlinearError::NonFinite);
        }
        Ok(Linearization {
            jacobian,
            residual,
            ground_kcl,
            residual_limits,
            ground_limit,
            branch_currents,
            bjt_terminal_currents,
            mosfet_terminal_currents,
            jfet_terminal_currents,
        })
    };
    let mut linearization = evaluate(&x)?;
    let mut last_update_ok = false;
    let mut last_diagnostics = Diagnostics {
        iterations: 0,
        max_kcl_residual_amps: f64::INFINITY,
        ground_kcl_residual_amps: 0.0,
        max_voltage_residual_volts: f64::INFINITY,
        max_voltage_update_volts: 0.0,
        max_current_update_amps: 0.0,
    };
    for iteration in 1..=options.max_iterations {
        let max_kcl = linearization
            .residual
            .iter()
            .take(nodes.len())
            .fold(linearization.ground_kcl.abs(), |a, r| a.max(r.abs()));
        let max_voltage = linearization
            .residual
            .iter()
            .skip(nodes.len())
            .fold(0.0_f64, |a, r| a.max(r.abs()));
        last_diagnostics = Diagnostics {
            iterations: iteration,
            max_kcl_residual_amps: max_kcl,
            ground_kcl_residual_amps: linearization.ground_kcl,
            max_voltage_residual_volts: max_voltage,
            ..last_diagnostics
        };
        if linearization.residual_norm(&linearization) <= 1.0 && last_update_ok {
            // Do not accept a zero-residual initial guess on a floating,
            // rank-deficient network.
            scaled_gaussian(linearization.jacobian, vec![0.0; dim])?;
            let mut voltages = BTreeMap::new();
            voltages.insert(NetId::Ground, 0.0);
            for (i, net) in nodes.iter().enumerate() {
                voltages.insert(net.clone(), x[i]);
            }
            return Ok(Report {
                node_voltages: voltages,
                branch_currents: linearization.branch_currents,
                bjt_terminal_currents: linearization.bjt_terminal_currents,
                mosfet_terminal_currents: linearization.mosfet_terminal_currents,
                jfet_terminal_currents: linearization.jfet_terminal_currents,
                diagnostics: last_diagnostics,
            });
        }

        let rhs = linearization.residual.iter().map(|r| -r).collect();
        let dx = scaled_gaussian(std::mem::take(&mut linearization.jacobian), rhs)?;
        if dx.iter().any(|v| !v.is_finite()) {
            return Err(NonlinearError::NonFinite);
        }

        // Start backtracking at the junction-limited trial step.
        let mut scale: f64 = 1.0;
        for device in &ordered_devices {
            let junction_steps: Vec<f64> = match device {
                Device::Diode { anode, cathode, .. } => vec![
                    node_ix.get(anode).map_or(0.0, |i| dx[*i])
                        - node_ix.get(cathode).map_or(0.0, |i| dx[*i]),
                ],
                Device::BjtNpn {
                    collector,
                    base,
                    emitter,
                    ..
                }
                | Device::BjtPnp {
                    collector,
                    base,
                    emitter,
                    ..
                } => {
                    let vb = node_ix.get(base).map_or(0.0, |i| dx[*i]);
                    vec![
                        vb - node_ix.get(emitter).map_or(0.0, |i| dx[*i]),
                        vb - node_ix.get(collector).map_or(0.0, |i| dx[*i]),
                    ]
                }
                Device::MosfetN {
                    drain,
                    gate,
                    source,
                    ..
                }
                | Device::MosfetP {
                    drain,
                    gate,
                    source,
                    ..
                } => {
                    let vd = node_ix.get(drain).map_or(0.0, |i| dx[*i]);
                    let vg = node_ix.get(gate).map_or(0.0, |i| dx[*i]);
                    let vs = node_ix.get(source).map_or(0.0, |i| dx[*i]);
                    vec![vg - vs, vd - vs]
                }
                Device::JfetN {
                    drain,
                    gate,
                    source,
                    ..
                }
                | Device::JfetP {
                    drain,
                    gate,
                    source,
                    ..
                } => {
                    let vd = node_ix.get(drain).map_or(0.0, |i| dx[*i]);
                    let vg = node_ix.get(gate).map_or(0.0, |i| dx[*i]);
                    let vs = node_ix.get(source).map_or(0.0, |i| dx[*i]);
                    vec![vg - vs, vg - vd, vd - vs]
                }
                _ => Vec::new(),
            };
            for dv in junction_steps {
                if dv.abs() > options.max_junction_step_volts {
                    scale = scale.min(options.max_junction_step_volts / dv.abs());
                }
            }
        }
        let (next_x, next_linearization) = damped_trial(evaluate, &linearization, &x, &dx, scale)?;
        let previous = std::mem::replace(&mut x, next_x);
        linearization = next_linearization;
        let mut update_ok = true;
        let mut max_voltage_update: f64 = 0.0;
        let mut max_current_update: f64 = 0.0;
        for i in 0..x.len() {
            let delta = (x[i] - previous[i]).abs();
            let (abstol, old) = if i < nodes.len() {
                max_voltage_update = max_voltage_update.max(delta);
                (options.v_abstol, previous[i])
            } else {
                max_current_update = max_current_update.max(delta);
                (options.i_abstol, previous[i])
            };
            update_ok &= delta <= abstol + options.reltol * old.abs().max(x[i].abs());
        }
        last_update_ok = update_ok;
        last_diagnostics.max_voltage_update_volts = max_voltage_update;
        last_diagnostics.max_current_update_amps = max_current_update;
    }
    Err(NonlinearError::NoConvergence {
        diagnostics: last_diagnostics,
    })
}

fn validate_options(options: Options) -> Result<(), NonlinearError> {
    for (valid, field) in [
        (options.max_iterations > 0, "max_iterations"),
        (options.reltol.is_finite() && options.reltol > 0.0, "reltol"),
        (
            options.v_abstol.is_finite() && options.v_abstol > 0.0,
            "v_abstol",
        ),
        (
            options.i_abstol.is_finite() && options.i_abstol > 0.0,
            "i_abstol",
        ),
        (
            options.max_junction_step_volts.is_finite() && options.max_junction_step_volts > 0.0,
            "max_junction_step_volts",
        ),
    ] {
        if !valid {
            return Err(NonlinearError::InvalidConfig { field });
        }
    }
    Ok(())
}

fn model_error(id: &ComponentRef, field: &'static str) -> NonlinearError {
    NonlinearError::InvalidModel {
        component: id.clone(),
        field,
    }
}

fn terminals(device: &Device) -> (&ComponentRef, &NetId, &NetId) {
    match device {
        Device::Resistor {
            id,
            positive,
            negative,
            ..
        }
        | Device::VoltageSource {
            id,
            positive,
            negative,
            ..
        }
        | Device::CurrentSource {
            id,
            positive,
            negative,
            ..
        } => (id, positive, negative),
        Device::Diode {
            id, anode, cathode, ..
        } => (id, anode, cathode),
        Device::BjtNpn {
            id,
            collector,
            emitter,
            ..
        }
        | Device::BjtPnp {
            id,
            collector,
            emitter,
            ..
        } => (id, collector, emitter),
        Device::MosfetN {
            id, drain, source, ..
        }
        | Device::MosfetP {
            id, drain, source, ..
        } => (id, drain, source),
        Device::JfetN {
            id, drain, source, ..
        }
        | Device::JfetP {
            id, drain, source, ..
        } => (id, drain, source),
    }
}

fn add_ground_kcl(ground: &mut f64, positive: &NetId, negative: &NetId, current: f64) {
    if *positive == NetId::Ground {
        *ground += current;
    }
    if *negative == NetId::Ground {
        *ground -= current;
    }
}

fn add_terminal_kcl_scale(
    incoming: &mut [f64],
    outgoing: &mut [f64],
    ground_in: &mut f64,
    ground_out: &mut f64,
    node: Option<usize>,
    current_into_device: f64,
) {
    let magnitude = current_into_device.abs();
    match (node, current_into_device >= 0.0) {
        (Some(i), true) => outgoing[i] += magnitude,
        (Some(i), false) => incoming[i] += magnitude,
        (None, true) => *ground_out += magnitude,
        (None, false) => *ground_in += magnitude,
    }
}

/// Ebers–Moll currents into C/B/E and the analytic Jacobian with columns
/// ordered C/B/E. PNP is evaluated at Veb/Vcb and terminal currents are
/// inverted, exactly as specified in T-302 Rev2.
fn evaluate_diode(model: &DiodeModel, voltage: f64) -> Result<(f64, f64), NonlinearError> {
    let thermal = model.emission_coefficient * VT;
    let saturation = model.saturation_current_amps;
    let resistance = model.series_resistance_ohms;
    if !voltage.is_finite() || thermal == 0.0 {
        return Err(NonlinearError::NonFinite);
    }
    let current_at = |junction: f64| {
        let exponent = junction / thermal;
        if exponent <= f64::MAX.ln() {
            saturation * exponent.exp_m1()
        } else {
            (saturation.ln() + exponent).exp() - saturation
        }
    };
    let junction = if resistance == 0.0 || voltage == 0.0 {
        voltage
    } else {
        // Terminal voltage is Vj + Rs * I(Vj), strictly increasing in Vj.
        // The signed interval between zero and terminal voltage brackets Vj.
        let mut low = voltage.min(0.0);
        let mut high = voltage.max(0.0);
        for _ in 0..96 {
            let midpoint = low.midpoint(high);
            if midpoint == low || midpoint == high {
                break;
            }
            if resistance.mul_add(current_at(midpoint), midpoint - voltage) < 0.0 {
                low = midpoint;
            } else {
                high = midpoint;
            }
        }
        low.midpoint(high)
    };
    let current = current_at(junction);
    let slope = (saturation.ln() + junction / thermal - thermal.ln()).exp();
    let conductance = if resistance == 0.0 {
        slope
    } else {
        (slope.recip() + resistance).recip()
    };
    let voltage_error = resistance.mul_add(current, junction - voltage);
    if !current.is_finite()
        || !conductance.is_finite()
        || !voltage_error.is_finite()
        || voltage_error.abs() > 128.0 * f64::EPSILON * voltage.abs()
    {
        return Err(NonlinearError::NonFinite);
    }
    Ok((current, conductance))
}

fn evaluate_bjt(
    model: &EbersMollModel,
    pnp: bool,
    vc: f64,
    vb: f64,
    ve: f64,
) -> Result<([f64; 3], [[f64; 3]; 3]), NonlinearError> {
    let polarity = if pnp { -1.0 } else { 1.0 };
    let vbe = polarity * (vb - ve);
    let vbc = polarity * (vb - vc);
    let vt_f = model.forward_emission_coefficient * VT;
    let vt_r = model.reverse_emission_coefficient * VT;
    let arg_f = vbe / vt_f;
    let arg_r = vbc / vt_r;
    if !arg_f.is_finite() || !arg_r.is_finite() || arg_f > f64::MAX.ln() || arg_r > f64::MAX.ln() {
        return Err(NonlinearError::NonFinite);
    }
    let exp_f = arg_f.exp();
    let exp_r = arg_r.exp();
    let is = model.saturation_current_amps;
    let ic0 = is * (exp_f - exp_r) - (is / model.reverse_beta) * (exp_r - 1.0);
    let ib0 = (is / model.forward_beta) * (exp_f - 1.0) + (is / model.reverse_beta) * (exp_r - 1.0);
    let ic = polarity * ic0;
    let ib = polarity * ib0;
    let ie = -(ic + ib);

    let dic_dbe = is * exp_f / vt_f;
    let dic_dbc = -is * (1.0 + 1.0 / model.reverse_beta) * exp_r / vt_r;
    let dib_dbe = (is / model.forward_beta) * exp_f / vt_f;
    let dib_dbc = (is / model.reverse_beta) * exp_r / vt_r;
    let ic_row = [-dic_dbc, dic_dbe + dic_dbc, -dic_dbe];
    let ib_row = [-dib_dbc, dib_dbe + dib_dbc, -dib_dbe];
    let ie_row = [
        -(ic_row[0] + ib_row[0]),
        -(ic_row[1] + ib_row[1]),
        -(ic_row[2] + ib_row[2]),
    ];
    if [ic, ib, ie]
        .iter()
        .chain([dic_dbe, dic_dbc, dib_dbe, dib_dbc].iter())
        .any(|value| !value.is_finite())
    {
        return Err(NonlinearError::NonFinite);
    }
    Ok(([ic, ib, ie], [ic_row, ib_row, ie_row]))
}

/// Shichman–Hodges Level 1 channel current and analytic terminal Jacobian.
/// Terminals and Jacobian columns are ordered D/G/S/B; gate and body currents
/// are identically zero in this channel-only slice.
fn evaluate_mosfet(
    model: &MosfetLevel1Model,
    pmos: bool,
    vd: f64,
    vg: f64,
    vs: f64,
    _vb: f64,
) -> Result<([f64; 4], [[f64; 4]; 4]), NonlinearError> {
    let polarity = if pmos { -1.0 } else { 1.0 };
    let vto = polarity * model.threshold_voltage;
    let beta = model.kp_amps_per_volt_squared * model.width_meters / model.length_meters;
    if !beta.is_finite() || beta <= 0.0 {
        return Err(NonlinearError::NonFinite);
    }
    let vds = polarity * (vd - vs);
    let (vgs, channel_vds, forward) = if vds >= 0.0 {
        (polarity * (vg - vs), vds, true)
    } else {
        (polarity * (vg - vd), -vds, false)
    };
    let overdrive = vgs - vto;
    let (magnitude, gm, gds) = if overdrive <= 0.0 {
        (0.0, 0.0, 0.0)
    } else if channel_vds < overdrive {
        let modulation = 1.0 + model.lambda_per_volt * channel_vds;
        let base = overdrive * channel_vds - 0.5 * channel_vds * channel_vds;
        (
            beta * base * modulation,
            beta * channel_vds * modulation,
            beta * (overdrive - channel_vds) * modulation + beta * base * model.lambda_per_volt,
        )
    } else {
        let square = 0.5 * beta * overdrive * overdrive;
        (
            square * (1.0 + model.lambda_per_volt * channel_vds),
            beta * overdrive * (1.0 + model.lambda_per_volt * channel_vds),
            square * model.lambda_per_volt,
        )
    };
    let drain = polarity * if forward { magnitude } else { -magnitude };
    let (d_drain, d_gate, d_source) = if forward {
        (gds, gm, -gm - gds)
    } else {
        (gm + gds, -gm, -gds)
    };
    let drain_row = [d_drain, d_gate, d_source, 0.0];
    let source_row = drain_row.map(|value| -value);
    if [drain, magnitude, gm, gds]
        .iter()
        .any(|value| !value.is_finite())
    {
        return Err(NonlinearError::NonFinite);
    }
    Ok((
        [drain, 0.0, -drain, 0.0],
        [drain_row, [0.0; 4], source_row, [0.0; 4]],
    ))
}

/// Classic SPICE JFET channel model with `B=1` plus two Shockley gate
/// junctions. Returns physical terminal currents/Jacobian and currents into
/// the gate from the source and drain junctions.
type JfetEvaluation = ([f64; 3], [[f64; 3]; 3], f64, f64);

fn evaluate_jfet(
    model: &JfetLevel1Model,
    pjf: bool,
    vd: f64,
    vg: f64,
    vs: f64,
) -> Result<JfetEvaluation, NonlinearError> {
    let polarity = if pjf { -1.0 } else { 1.0 };
    let vgs = polarity * (vg - vs);
    let vgd = polarity * (vg - vd);
    let vds = vgs - vgd;
    // SPICE model-card VTO is negative for NJF and positive for PJF; normalize
    // it with device polarity just like the terminal voltages.
    let vto = polarity * model.threshold_voltage;
    let beta = model.beta_amps_per_volt_squared;
    let (channel, gm, gds, reverse) = if vds >= 0.0 {
        let overdrive = vgs - vto;
        if overdrive <= 0.0 {
            (0.0, 0.0, 0.0, false)
        } else if overdrive <= vds {
            let scale = 1.0 + model.lambda_per_volt * vds;
            (
                beta * scale * overdrive * overdrive,
                2.0 * beta * scale * overdrive,
                beta * model.lambda_per_volt * overdrive * overdrive,
                false,
            )
        } else {
            let square_term = vds * (2.0 * overdrive - vds);
            let scale = 1.0 + model.lambda_per_volt * vds;
            (
                beta * scale * square_term,
                2.0 * beta * scale * vds,
                beta * (model.lambda_per_volt * square_term
                    + scale * (2.0 * overdrive - 2.0 * vds)),
                false,
            )
        }
    } else {
        let overdrive = vgd - vto;
        if overdrive <= 0.0 {
            (0.0, 0.0, 0.0, true)
        } else if overdrive <= -vds {
            let scale = 1.0 - model.lambda_per_volt * vds;
            (
                -beta * scale * overdrive * overdrive,
                -2.0 * beta * scale * overdrive,
                beta * model.lambda_per_volt * overdrive * overdrive,
                true,
            )
        } else {
            let square_term = vds * (2.0 * overdrive + vds);
            let scale = 1.0 - model.lambda_per_volt * vds;
            (
                beta * scale * square_term,
                2.0 * beta * scale * vds,
                beta * (-model.lambda_per_volt * square_term
                    + scale * (2.0 * overdrive + 2.0 * vds)),
                true,
            )
        }
    };
    let thermal = model.gate_emission_coefficient * VT;
    let arg_gs = vgs / thermal;
    let arg_gd = vgd / thermal;
    if ![arg_gs, arg_gd].iter().all(|v| v.is_finite())
        || arg_gs > f64::MAX.ln()
        || arg_gd > f64::MAX.ln()
    {
        return Err(NonlinearError::NonFinite);
    }
    let exp_gs = arg_gs.exp();
    let exp_gd = arg_gd.exp();
    let is = model.gate_saturation_current_amps;
    let igs_norm = is * (exp_gs - 1.0);
    let igd_norm = is * (exp_gd - 1.0);
    let ggs = is * exp_gs / thermal;
    let ggd = is * exp_gd / thermal;
    let channel_row = if reverse {
        [gds - gm, gm, -gds]
    } else {
        [gds, gm, -gm - gds]
    };
    let drain_row = [channel_row[0] + ggd, channel_row[1] - ggd, channel_row[2]];
    let gate_row = [-ggd, ggs + ggd, -ggs];
    let source_row = [
        -channel_row[0],
        -channel_row[1] - ggs,
        -channel_row[2] + ggs,
    ];
    let currents = [
        polarity * (channel - igd_norm),
        polarity * (igs_norm + igd_norm),
        polarity * (-channel - igs_norm),
    ];
    if currents
        .iter()
        .chain([channel, gm, gds, ggs, ggd].iter())
        .any(|value| !value.is_finite())
    {
        return Err(NonlinearError::NonFinite);
    }
    Ok((
        currents,
        [drain_row, gate_row, source_row],
        polarity * igs_norm,
        polarity * igd_norm,
    ))
}

/// Stamp physical branch current and its Jacobian at the current iterate.
fn stamp_branch(
    jacobian: &mut [Vec<f64>],
    residual: &mut [f64],
    p: Option<usize>,
    m: Option<usize>,
    current: f64,
    conductance: f64,
) {
    if let Some(i) = p {
        residual[i] += current;
        if conductance != 0.0 {
            jacobian[i][i] += conductance;
            if let Some(j) = m {
                jacobian[i][j] -= conductance;
            }
        }
    }
    if let Some(j) = m {
        residual[j] -= current;
        if conductance != 0.0 {
            jacobian[j][j] += conductance;
            if let Some(i) = p {
                jacobian[j][i] -= conductance;
            }
        }
    }
}

fn add_kcl_scale(
    incoming: &mut [f64],
    outgoing: &mut [f64],
    ground_in: &mut f64,
    ground_out: &mut f64,
    positive: Option<usize>,
    negative: Option<usize>,
    current: f64,
) {
    let magnitude = current.abs();
    let at_positive_out = current >= 0.0;
    let at_negative_out = current < 0.0;
    match (positive, at_positive_out) {
        (Some(i), true) => outgoing[i] += magnitude,
        (Some(i), false) => incoming[i] += magnitude,
        (None, true) => *ground_out += magnitude,
        (None, false) => *ground_in += magnitude,
    }
    match (negative, at_negative_out) {
        (Some(i), true) => outgoing[i] += magnitude,
        (Some(i), false) => incoming[i] += magnitude,
        (None, true) => *ground_out += magnitude,
        (None, false) => *ground_in += magnitude,
    }
}

fn scaled_gaussian(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Result<Vec<f64>, NonlinearError> {
    let n = b.len();
    let mut scales: Vec<_> = a
        .iter()
        .map(|row| row.iter().fold(0.0_f64, |m, v| m.max(v.abs())))
        .collect();
    if scales.iter().any(|s| !s.is_finite() || *s == 0.0) {
        return Err(NonlinearError::Singular { column: 0 });
    }
    for k in 0..n {
        let pivot = (k..n)
            .max_by(|&i, &j| {
                (a[i][k].abs() / scales[i])
                    .total_cmp(&(a[j][k].abs() / scales[j]))
                    .then_with(|| j.cmp(&i))
            })
            .ok_or(NonlinearError::Singular { column: k })?;
        let scaled_pivot = a[pivot][k].abs() / scales[pivot];
        if scaled_pivot <= n as f64 * f64::EPSILON {
            return Err(NonlinearError::Singular { column: k });
        }
        a.swap(k, pivot);
        b.swap(k, pivot);
        scales.swap(k, pivot);
        let pivot_tail = a[k][k + 1..].to_vec();
        for i in k + 1..n {
            let factor = a[i][k] / a[k][k];
            for (j, value) in a[i].iter_mut().enumerate().skip(k + 1) {
                *value -= factor * pivot_tail[j - k - 1];
            }
            b[i] -= factor * b[k];
        }
    }
    for i in (0..n).rev() {
        for j in i + 1..n {
            b[i] -= a[i][j] * b[j];
        }
        b[i] /= a[i][i];
    }
    if b.iter().any(|v| !v.is_finite()) {
        Err(NonlinearError::NonFinite)
    } else {
        Ok(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::netlist::{Design, Endpoint, NetDeclaration, Scoped, Sheet, Terminal};
    use neocicu_model::{Component, Parameter, Pin, PinKind};

    fn id(value: &str) -> ComponentRef {
        Scoped {
            path: vec![],
            local: value.into(),
        }
    }
    fn net(value: &str) -> NetId {
        NetId::Implicit(Scoped {
            path: vec![],
            local: Terminal::Junction(value.into()),
        })
    }
    fn diode(id_value: &str, anode: NetId, cathode: NetId) -> Device {
        Device::Diode {
            id: id(id_value),
            anode,
            cathode,
            model: DiodeModel {
                saturation_current_amps: 1e-14,
                emission_coefficient: 1.0,
                series_resistance_ohms: 0.0,
            },
        }
    }
    fn bjt_model() -> EbersMollModel {
        EbersMollModel {
            saturation_current_amps: 1e-16,
            forward_beta: 100.0,
            reverse_beta: 1.0,
            forward_emission_coefficient: 1.0,
            reverse_emission_coefficient: 1.0,
        }
    }
    fn mosfet_model(pmos: bool, lambda: f64) -> MosfetLevel1Model {
        MosfetLevel1Model {
            threshold_voltage: if pmos { -1.0 } else { 1.0 },
            kp_amps_per_volt_squared: 2e-5,
            width_meters: 100e-6,
            length_meters: 10e-6,
            lambda_per_volt: lambda,
        }
    }
    fn jfet_model(pjf: bool, lambda: f64) -> JfetLevel1Model {
        JfetLevel1Model {
            threshold_voltage: if pjf { 2.0 } else { -2.0 },
            beta_amps_per_volt_squared: 1e-4,
            lambda_per_volt: lambda,
            gate_saturation_current_amps: 1e-14,
            gate_emission_coefficient: 1.0,
        }
    }
    fn tight_options() -> Options {
        Options {
            reltol: 1e-9,
            v_abstol: 1e-10,
            i_abstol: 1e-12,
            max_junction_step_volts: 0.15,
            ..Options::default()
        }
    }

    fn cross_coupled_latch(select_q1: bool) -> (Vec<Device>, NetId, NetId) {
        let vcc = net("VCC");
        let c1 = net("C1");
        let b1 = net("B1");
        let c2 = net("C2");
        let b2 = net("B2");
        let mut devices = vec![Device::VoltageSource {
            id: id("VCC"),
            positive: vcc.clone(),
            negative: NetId::Ground,
            voltage: 5.0,
        }];
        for (rid, collector) in [("RC1", &c1), ("RC2", &c2)] {
            devices.push(Device::Resistor {
                id: id(rid),
                positive: vcc.clone(),
                negative: collector.clone(),
                resistance_ohms: 10_000.0,
            });
        }
        for (rid, base, collector) in [("RB1", &b1, &c2), ("RB2", &b2, &c1)] {
            devices.push(Device::Resistor {
                id: id(rid),
                positive: collector.clone(),
                negative: base.clone(),
                resistance_ohms: 100_000.0,
            });
        }
        // Explicit asymmetry selects Q1 as the conducting side deterministically.
        devices.push(Device::Resistor {
            id: id("RBIAS"),
            positive: vcc,
            negative: if select_q1 { b1.clone() } else { b2.clone() },
            resistance_ohms: 10_000.0,
        });
        devices.push(Device::BjtNpn {
            id: id("Q1"),
            collector: c1.clone(),
            base: b1,
            emitter: NetId::Ground,
            model: bjt_model(),
        });
        devices.push(Device::BjtNpn {
            id: id("Q2"),
            collector: c2.clone(),
            base: b2,
            emitter: NetId::Ground,
            model: bjt_model(),
        });
        (devices, c1, c2)
    }
    fn clamp() -> (Vec<Device>, NetId) {
        let out = net("out");
        let supply = net("supply");
        (
            vec![
                Device::VoltageSource {
                    id: id("V1"),
                    positive: supply.clone(),
                    negative: NetId::Ground,
                    voltage: 5.0,
                },
                Device::Resistor {
                    id: id("R1"),
                    positive: supply,
                    negative: out.clone(),
                    resistance_ohms: 1000.0,
                },
                diode("D1", out.clone(), NetId::Ground),
            ],
            out,
        )
    }

    fn flat_net(sheet: &mut Sheet, declaration: &str, endpoints: Vec<Endpoint>, ground: bool) {
        sheet.nets.insert(
            declaration.into(),
            NetDeclaration {
                endpoints,
                ground,
                ..NetDeclaration::default()
            },
        );
    }

    fn adapter_diode_fixture(
        reverse_order: bool,
    ) -> (Design, BTreeMap<ComponentRef, FlatDeviceBinding>) {
        fn component(
            reference: &str,
            id_value: &str,
            kind: ComponentKind,
            value: &str,
            pins: &[&str],
            reverse: bool,
        ) -> Component {
            let mut component = Component::new(reference, kind, value).with_id(id_value);
            let mut pins = pins.to_vec();
            if reverse {
                pins.reverse();
            }
            for pin in pins {
                component = component.with_pin(Pin::new(pin, PinKind::Passive));
            }
            component
        }
        let mut sheet = Sheet::default();
        let mut components = vec![
            component(
                "V1",
                "supply_source",
                ComponentKind::VoltageSource,
                "legacy 5 V display only",
                &["p", "n"],
                reverse_order,
            )
            .with_parameter(Parameter::quantity("voltage", 5.0, Unit::Volt)),
            component(
                "R1",
                "load_resistor",
                ComponentKind::Resistor,
                "legacy 1k display only",
                &["p", "n"],
                reverse_order,
            )
            .with_parameter(Parameter::quantity("resistance", 1000.0, Unit::Ohm)),
            component(
                "D1",
                "clamp_diode",
                ComponentKind::Diode,
                "",
                &["a", "k"],
                reverse_order,
            ),
        ];
        if reverse_order {
            components.reverse();
        }
        for component in components {
            sheet.model.add(component);
        }
        flat_net(
            &mut sheet,
            "supply",
            vec![
                Endpoint::pin("supply_source", "p"),
                Endpoint::pin("load_resistor", "p"),
            ],
            false,
        );
        flat_net(
            &mut sheet,
            "out",
            vec![
                Endpoint::pin("load_resistor", "n"),
                Endpoint::pin("clamp_diode", "a"),
            ],
            false,
        );
        flat_net(
            &mut sheet,
            "ground",
            vec![
                Endpoint::pin("supply_source", "n"),
                Endpoint::pin("clamp_diode", "k"),
            ],
            true,
        );
        let design = Design {
            sheets: BTreeMap::from([("main".into(), sheet)]),
            ..Design::default()
        };
        let bindings = BTreeMap::from([
            (
                id("supply_source"),
                FlatDeviceBinding::VoltageSource {
                    positive: "p".into(),
                    negative: "n".into(),
                },
            ),
            (
                id("load_resistor"),
                FlatDeviceBinding::Resistor {
                    positive: "p".into(),
                    negative: "n".into(),
                },
            ),
            (
                id("clamp_diode"),
                FlatDeviceBinding::Diode {
                    anode: "a".into(),
                    cathode: "k".into(),
                    model: DiodeModel {
                        saturation_current_amps: 1e-14,
                        emission_coefficient: 1.0,
                        series_resistance_ohms: 0.0,
                    },
                },
            ),
        ]);
        (design, bindings)
    }

    #[test]
    fn flat_adapter_preserves_ids_ground_and_nets_and_is_pin_order_invariant() {
        let (design, bindings) = adapter_diode_fixture(false);
        let flat = design.flatten("main").unwrap();
        let devices = adapt_flatnetlist(&flat, &bindings).unwrap();
        let resistor = id("load_resistor");
        let output = flat
            .net_for_pin(&resistor, &PinId::from("n"))
            .unwrap()
            .clone();
        assert!(matches!(
            devices.iter().find(|device| terminals(device).0 == &resistor),
            Some(Device::Resistor {
                positive: NetId::Explicit(_),
                negative,
                resistance_ohms: 1000.0,
                ..
            }) if negative == &output
        ));
        assert!(devices.iter().any(|device| {
            matches!(device, Device::Diode { id: component, cathode: NetId::Ground, .. }
                if component == &id("clamp_diode"))
        }));
        let report = solve(&devices, tight_options()).unwrap();
        assert!((report.node_voltages[&output] - 0.6928878323821919).abs() < 1e-8);

        let (permuted, permuted_bindings) = adapter_diode_fixture(true);
        let flat_permuted = permuted.flatten("main").unwrap();
        let permuted_devices = adapt_flatnetlist(&flat_permuted, &permuted_bindings).unwrap();
        assert_eq!(devices, permuted_devices);
        let permuted_report = solve(&permuted_devices, tight_options()).unwrap();
        assert_eq!(
            report.node_voltages[&output],
            permuted_report.node_voltages[&output]
        );
    }

    #[test]
    fn flat_adapter_preserves_scoped_hierarchical_component_ids() {
        let mut child = Sheet::default();
        child.ports.extend(["left".into(), "right".into()]);
        child.model.add(
            Component::new("R1", ComponentKind::Resistor, "ignored")
                .with_id("resistor_id")
                .with_pin(Pin::new("left", PinKind::Passive))
                .with_pin(Pin::new("right", PinKind::Passive))
                .with_parameter(Parameter::quantity("resistance", 2200.0, Unit::Ohm)),
        );
        flat_net(
            &mut child,
            "left_node",
            vec![
                Endpoint::pin("resistor_id", "left"),
                neocicu_model::netlist::Terminal::Port("left".into()).into(),
            ],
            false,
        );
        flat_net(
            &mut child,
            "right_node",
            vec![
                Endpoint::pin("resistor_id", "right"),
                neocicu_model::netlist::Terminal::Port("right".into()).into(),
            ],
            false,
        );
        let mut root = Sheet::default();
        root.instances.insert("X1".into(), "resistor_sheet".into());
        flat_net(
            &mut root,
            "supply",
            vec![Endpoint::ChildPort {
                instance: "X1".into(),
                port: "left".into(),
            }],
            false,
        );
        flat_net(
            &mut root,
            "ground",
            vec![Endpoint::ChildPort {
                instance: "X1".into(),
                port: "right".into(),
            }],
            true,
        );
        let design = Design {
            sheets: BTreeMap::from([("main".into(), root), ("resistor_sheet".into(), child)]),
            ..Design::default()
        };
        let flat = design.flatten("main").unwrap();
        let component = Scoped {
            path: vec!["X1".into()],
            local: "resistor_id".into(),
        };
        let bindings = BTreeMap::from([(
            component.clone(),
            FlatDeviceBinding::Resistor {
                positive: "left".into(),
                negative: "right".into(),
            },
        )]);
        let devices = adapt_flatnetlist(&flat, &bindings).unwrap();
        assert!(matches!(
            &devices[0],
            Device::Resistor { id: actual, positive: NetId::Explicit(_), negative: NetId::Ground, .. }
                if actual == &component
        ));
    }

    #[test]
    fn flat_adapter_rejects_missing_duplicate_unconnected_and_inconsistent_metadata() {
        let (design, base_bindings) = adapter_diode_fixture(false);
        let flat = design.flatten("main").unwrap();
        let mut missing = base_bindings.clone();
        missing.remove(&id("load_resistor"));
        assert!(matches!(
            adapt_flatnetlist(&flat, &missing),
            Err(FlatAdapterError::MissingBinding(component)) if component == id("load_resistor")
        ));

        let mut duplicate_role = base_bindings.clone();
        duplicate_role.insert(
            id("load_resistor"),
            FlatDeviceBinding::Resistor {
                positive: "p".into(),
                negative: "p".into(),
            },
        );
        assert!(matches!(
            adapt_flatnetlist(&flat, &duplicate_role),
            Err(FlatAdapterError::DuplicateRolePin { component, .. })
                if component == id("load_resistor")
        ));

        let mut unknown_pin = base_bindings.clone();
        unknown_pin.insert(
            id("load_resistor"),
            FlatDeviceBinding::Resistor {
                positive: "missing".into(),
                negative: "n".into(),
            },
        );
        assert!(matches!(
            adapt_flatnetlist(&flat, &unknown_pin),
            Err(FlatAdapterError::UnknownPin { component, .. })
                if component == id("load_resistor")
        ));

        let mut unbound_design = design.clone();
        unbound_design
            .sheets
            .get_mut("main")
            .unwrap()
            .model
            .components
            .iter_mut()
            .find(|component| component.id.as_str() == "load_resistor")
            .unwrap()
            .pins
            .push(Pin::new("extra", PinKind::Passive));
        let unbound_flat = unbound_design.flatten("main").unwrap();
        assert!(matches!(
            adapt_flatnetlist(&unbound_flat, &base_bindings),
            Err(FlatAdapterError::UnboundPin { component, pin })
                if component == id("load_resistor") && pin == PinId::from("extra")
        ));

        let (mut unconnected_design, bindings) = adapter_diode_fixture(false);
        unconnected_design
            .sheets
            .get_mut("main")
            .unwrap()
            .nets
            .get_mut("out")
            .unwrap()
            .endpoints
            .retain(|endpoint| endpoint != &Endpoint::pin("load_resistor", "n"));
        let unconnected_flat = unconnected_design.flatten("main").unwrap();
        assert!(matches!(
            adapt_flatnetlist(&unconnected_flat, &bindings),
            Err(FlatAdapterError::UnconnectedPin { component, .. })
                if component == id("load_resistor")
        ));

        let mut mismatch = base_bindings.clone();
        mismatch.insert(
            id("load_resistor"),
            FlatDeviceBinding::VoltageSource {
                positive: "p".into(),
                negative: "n".into(),
            },
        );
        assert!(matches!(
            adapt_flatnetlist(&flat, &mismatch),
            Err(FlatAdapterError::KindMismatch { component, .. })
                if component == id("load_resistor")
        ));

        let mut missing_parameter_design = design.clone();
        missing_parameter_design
            .sheets
            .get_mut("main")
            .unwrap()
            .model
            .components
            .iter_mut()
            .find(|component| component.id.as_str() == "load_resistor")
            .unwrap()
            .parameters
            .clear();
        let missing_parameter_flat = missing_parameter_design.flatten("main").unwrap();
        assert!(matches!(
            adapt_flatnetlist(&missing_parameter_flat, &base_bindings),
            Err(FlatAdapterError::MissingParameter { component, name: "resistance" })
                if component == id("load_resistor")
        ));

        let mut duplicate_parameter_design = design.clone();
        let resistor = duplicate_parameter_design
            .sheets
            .get_mut("main")
            .unwrap()
            .model
            .components
            .iter_mut()
            .find(|component| component.id.as_str() == "load_resistor")
            .unwrap();
        resistor.parameters.push(resistor.parameters[0].clone());
        let duplicate_parameter_flat = duplicate_parameter_design.flatten("main").unwrap();
        assert!(matches!(
            adapt_flatnetlist(&duplicate_parameter_flat, &base_bindings),
            Err(FlatAdapterError::DuplicateParameter { component, name: "resistance" })
                if component == id("load_resistor")
        ));

        let mut wrong_unit_design = design.clone();
        wrong_unit_design
            .sheets
            .get_mut("main")
            .unwrap()
            .model
            .components
            .iter_mut()
            .find(|component| component.id.as_str() == "load_resistor")
            .unwrap()
            .parameters[0]
            .unit = Unit::Volt;
        let wrong_unit_flat = wrong_unit_design.flatten("main").unwrap();
        assert!(matches!(
            adapt_flatnetlist(&wrong_unit_flat, &base_bindings),
            Err(FlatAdapterError::InvalidParameter { component, name: "resistance" })
                if component == id("load_resistor")
        ));

        let mut extra_design = design.clone();
        extra_design
            .sheets
            .get_mut("main")
            .unwrap()
            .model
            .components
            .iter_mut()
            .find(|component| component.id.as_str() == "load_resistor")
            .unwrap()
            .parameters
            .push(Parameter::number("unsupported", 7.0));
        let extra_flat = extra_design.flatten("main").unwrap();
        assert!(matches!(
            adapt_flatnetlist(&extra_flat, &base_bindings),
            Err(FlatAdapterError::UnsupportedParameter { component, .. })
                if component == id("load_resistor")
        ));

        let mut unsupported_design = design.clone();
        unsupported_design
            .sheets
            .get_mut("main")
            .unwrap()
            .model
            .components
            .iter_mut()
            .find(|component| component.id.as_str() == "clamp_diode")
            .unwrap()
            .kind = ComponentKind::Capacitor;
        let unsupported_flat = unsupported_design.flatten("main").unwrap();
        assert!(matches!(
            adapt_flatnetlist(&unsupported_flat, &base_bindings),
            Err(FlatAdapterError::UnsupportedKind { component, .. })
                if component == id("clamp_diode")
        ));

        let mut extra_binding = base_bindings;
        extra_binding.insert(
            id("not_in_flat"),
            FlatDeviceBinding::Resistor {
                positive: "p".into(),
                negative: "n".into(),
            },
        );
        assert!(matches!(
            adapt_flatnetlist(&flat, &extra_binding),
            Err(FlatAdapterError::ExtraneousBinding(component))
                if component == id("not_in_flat")
        ));
    }

    #[test]
    fn flat_adapter_maps_explicit_typed_current_source_and_resistor() {
        let mut sheet = Sheet::default();
        sheet.model.add(
            Component::new("I1", ComponentKind::CurrentSource, "display only")
                .with_id("current_source")
                .with_pin(Pin::new("p", PinKind::Passive))
                .with_pin(Pin::new("n", PinKind::Passive))
                .with_parameter(Parameter::quantity("current", 1e-3, Unit::Ampere)),
        );
        sheet.model.add(
            Component::new("R1", ComponentKind::Resistor, "display only")
                .with_id("resistor")
                .with_pin(Pin::new("p", PinKind::Passive))
                .with_pin(Pin::new("n", PinKind::Passive))
                .with_parameter(Parameter::quantity("resistance", 1000.0, Unit::Ohm)),
        );
        flat_net(
            &mut sheet,
            "node",
            vec![
                Endpoint::pin("current_source", "n"),
                Endpoint::pin("resistor", "p"),
            ],
            false,
        );
        flat_net(
            &mut sheet,
            "ground",
            vec![
                Endpoint::pin("current_source", "p"),
                Endpoint::pin("resistor", "n"),
            ],
            true,
        );
        let design = Design {
            sheets: BTreeMap::from([("main".into(), sheet)]),
            ..Design::default()
        };
        let flat = design.flatten("main").unwrap();
        let bindings = BTreeMap::from([
            (
                id("current_source"),
                FlatDeviceBinding::CurrentSource {
                    positive: "p".into(),
                    negative: "n".into(),
                },
            ),
            (
                id("resistor"),
                FlatDeviceBinding::Resistor {
                    positive: "p".into(),
                    negative: "n".into(),
                },
            ),
        ]);
        let devices = adapt_flatnetlist(&flat, &bindings).unwrap();
        let report = solve(&devices, tight_options()).unwrap();
        let node = flat
            .net_for_pin(&id("resistor"), &PinId::from("p"))
            .unwrap();
        assert!((report.node_voltages[node] - 1.0).abs() < 1e-10);
        assert!((report.branch_currents[&id("current_source")] - 1e-3).abs() < 1e-12);
    }

    #[test]
    fn flat_adapter_bjt_solution_matches_independent_ebers_moll_load_line() {
        let mut sheet = Sheet::default();
        sheet.model.add(
            Component::new("VCC", ComponentKind::VoltageSource, "display only")
                .with_id("vcc")
                .with_pin(Pin::new("p", PinKind::Passive))
                .with_pin(Pin::new("n", PinKind::Passive))
                .with_parameter(Parameter::quantity("voltage", 5.0, Unit::Volt)),
        );
        sheet.model.add(
            Component::new("VBE", ComponentKind::VoltageSource, "display only")
                .with_id("vbe")
                .with_pin(Pin::new("p", PinKind::Passive))
                .with_pin(Pin::new("n", PinKind::Passive))
                .with_parameter(Parameter::quantity("voltage", 0.7, Unit::Volt)),
        );
        sheet.model.add(
            Component::new("RC", ComponentKind::Resistor, "display only")
                .with_id("rc")
                .with_pin(Pin::new("p", PinKind::Passive))
                .with_pin(Pin::new("n", PinKind::Passive))
                .with_parameter(Parameter::quantity("resistance", 1000.0, Unit::Ohm)),
        );
        sheet.model.add(
            Component::new("Q1", ComponentKind::BjtNpn, "")
                .with_id("q1")
                .with_pin(Pin::new("c", PinKind::Passive))
                .with_pin(Pin::new("b", PinKind::Passive))
                .with_pin(Pin::new("e", PinKind::Passive)),
        );
        flat_net(
            &mut sheet,
            "supply",
            vec![Endpoint::pin("vcc", "p"), Endpoint::pin("rc", "p")],
            false,
        );
        flat_net(
            &mut sheet,
            "base",
            vec![Endpoint::pin("vbe", "p"), Endpoint::pin("q1", "b")],
            false,
        );
        flat_net(
            &mut sheet,
            "collector",
            vec![Endpoint::pin("rc", "n"), Endpoint::pin("q1", "c")],
            false,
        );
        flat_net(
            &mut sheet,
            "ground",
            vec![
                Endpoint::pin("vcc", "n"),
                Endpoint::pin("vbe", "n"),
                Endpoint::pin("q1", "e"),
            ],
            true,
        );
        let design = Design {
            sheets: BTreeMap::from([("main".into(), sheet)]),
            ..Design::default()
        };
        let flat = design.flatten("main").unwrap();
        let bindings = BTreeMap::from([
            (
                id("vcc"),
                FlatDeviceBinding::VoltageSource {
                    positive: "p".into(),
                    negative: "n".into(),
                },
            ),
            (
                id("vbe"),
                FlatDeviceBinding::VoltageSource {
                    positive: "p".into(),
                    negative: "n".into(),
                },
            ),
            (
                id("rc"),
                FlatDeviceBinding::Resistor {
                    positive: "p".into(),
                    negative: "n".into(),
                },
            ),
            (
                id("q1"),
                FlatDeviceBinding::BjtNpn {
                    collector: "c".into(),
                    base: "b".into(),
                    emitter: "e".into(),
                    model: bjt_model(),
                },
            ),
        ]);
        let devices = adapt_flatnetlist(&flat, &bindings).unwrap();
        let report = solve(&devices, tight_options()).unwrap();
        let collector_net = flat.net_for_pin(&id("q1"), &PinId::from("c")).unwrap();
        let vc = report.node_voltages[collector_net];
        let model = bjt_model();
        let residual = |candidate: f64| {
            let ic = independent_ebers_moll_currents(model, false, candidate, 0.7, 0.0)[0];
            (5.0 - candidate) / 1000.0 - ic
        };
        let (mut low, mut high) = (0.0, 5.0);
        for _ in 0..100 {
            let middle = 0.5 * (low + high);
            if residual(middle) > 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        let expected_vc = 0.5 * (low + high);
        assert!((vc - expected_vc).abs() < 1e-8);
        let expected_terminals = independent_ebers_moll_currents(model, false, vc, 0.7, 0.0);
        let actual = report.bjt_terminal_currents[&id("q1")];
        assert!((actual.collector_amps - expected_terminals[0]).abs() < 1e-10);
        assert!((actual.base_amps - expected_terminals[1]).abs() < 1e-12);
        assert!((actual.emitter_amps - expected_terminals[2]).abs() < 1e-10);
        assert!(report.diagnostics.max_kcl_residual_amps < 1e-10);
    }

    #[test]
    fn analytic_clamp_checks_voltage_current_residuals_and_polarity() {
        let (devices, out) = clamp();
        let report = solve(&devices, tight_options()).unwrap();
        let expected_v = 0.6928878323821919;
        let expected_i = 0.004307112167617788;
        assert!((report.node_voltages[&out] - expected_v).abs() < 1e-8);
        assert!((report.branch_currents[&id("V1")] + expected_i).abs() < 1e-8);
        assert!((report.branch_currents[&id("D1")] - expected_i).abs() < 1e-8);
        assert!(report.diagnostics.max_kcl_residual_amps <= 1e-11);
        let independently_summed_ground =
            -report.branch_currents[&id("V1")] - report.branch_currents[&id("D1")];
        assert!(
            (report.diagnostics.ground_kcl_residual_amps - independently_summed_ground).abs()
                < 1e-14
        );
        assert!(report.diagnostics.max_voltage_residual_volts <= 1e-10);
        assert_eq!(report, solve(&devices, tight_options()).unwrap());
        let reversed: Vec<_> = devices.iter().cloned().rev().collect();
        assert_eq!(report, solve(&reversed, tight_options()).unwrap());
    }

    #[test]
    fn hard_forward_case_uses_junction_step_limiter_and_converges() {
        // Numerical stress fixture only, not physical device parameters or a
        // rating: the explicit source forces ~13 A through a tiny model diode.
        let hot = net("hot");
        let devices = vec![
            Device::VoltageSource {
                id: id("V1"),
                positive: hot.clone(),
                negative: NetId::Ground,
                voltage: 0.9,
            },
            diode("D1", hot, NetId::Ground),
        ];
        let report = solve(&devices, tight_options()).unwrap();
        assert!((report.node_voltages[&net("hot")] - 0.9).abs() < 1e-12);
        assert!(report.diagnostics.iterations > 1);
        let expected_current = 12.935364370530712;
        assert!((report.branch_currents[&id("D1")] / expected_current - 1.0).abs() < 1e-12);
        assert!((report.branch_currents[&id("V1")] / -expected_current - 1.0).abs() < 1e-12);
        assert!(report.diagnostics.max_kcl_residual_amps / expected_current < 1e-12);
        assert!(report.diagnostics.ground_kcl_residual_amps.abs() / expected_current < 1e-12);
        assert!(report.diagnostics.max_voltage_residual_volts < 1e-10);
    }

    fn solve_bjt(pnp: bool, vbe: f64, vbc: f64) -> Report {
        let base_v = if pnp { -vbe } else { vbe };
        let collector_v = if pnp { vbc - vbe } else { vbe - vbc };
        let collector = net("collector");
        let base = net("base");
        let transistor = if pnp {
            Device::BjtPnp {
                id: id("Q1"),
                collector: collector.clone(),
                base: base.clone(),
                emitter: NetId::Ground,
                model: bjt_model(),
            }
        } else {
            Device::BjtNpn {
                id: id("Q1"),
                collector: collector.clone(),
                base: base.clone(),
                emitter: NetId::Ground,
                model: bjt_model(),
            }
        };
        solve(
            &[
                Device::VoltageSource {
                    id: id("VC"),
                    positive: collector,
                    negative: NetId::Ground,
                    voltage: collector_v,
                },
                Device::VoltageSource {
                    id: id("VB"),
                    positive: base,
                    negative: NetId::Ground,
                    voltage: base_v,
                },
                transistor,
            ],
            tight_options(),
        )
        .unwrap()
    }

    fn solve_mosfet(pmos: bool, vd: f64, vg: f64, vs: f64) -> Report {
        let drain = if vd == 0.0 {
            NetId::Ground
        } else {
            net("drain")
        };
        let gate = if vg == 0.0 {
            NetId::Ground
        } else {
            net("gate")
        };
        let source = if vs == 0.0 {
            NetId::Ground
        } else {
            net("source")
        };
        let body = NetId::Ground;
        let mut devices = Vec::new();
        for (source_id, node, voltage) in
            [("VD", &drain, vd), ("VG", &gate, vg), ("VS", &source, vs)]
        {
            if voltage != 0.0 {
                devices.push(Device::VoltageSource {
                    id: id(source_id),
                    positive: node.clone(),
                    negative: NetId::Ground,
                    voltage,
                });
            }
        }
        devices.push(if pmos {
            Device::MosfetP {
                id: id("M1"),
                drain,
                gate,
                source,
                body,
                model: mosfet_model(true, 0.0),
            }
        } else {
            Device::MosfetN {
                id: id("M1"),
                drain,
                gate,
                source,
                body,
                model: mosfet_model(false, 0.0),
            }
        });
        solve(&devices, tight_options()).unwrap()
    }

    fn solve_jfet(
        pjf: bool,
        vgs_normalized: f64,
        vds_normalized: f64,
    ) -> Result<Report, NonlinearError> {
        let polarity = if pjf { -1.0 } else { 1.0 };
        let vd = polarity * vds_normalized;
        let vg = polarity * vgs_normalized;
        let drain = if vd == 0.0 {
            NetId::Ground
        } else {
            net("drain")
        };
        let gate = if vg == 0.0 {
            NetId::Ground
        } else {
            net("gate")
        };
        let mut devices = Vec::new();
        for (source_id, node, voltage) in [("VD", &drain, vd), ("VG", &gate, vg)] {
            if voltage != 0.0 {
                devices.push(Device::VoltageSource {
                    id: id(source_id),
                    positive: node.clone(),
                    negative: NetId::Ground,
                    voltage,
                });
            }
        }
        devices.push(if pjf {
            Device::JfetP {
                id: id("J1"),
                drain,
                gate,
                source: NetId::Ground,
                model: jfet_model(true, 0.0),
            }
        } else {
            Device::JfetN {
                id: id("J1"),
                drain,
                gate,
                source: NetId::Ground,
                model: jfet_model(false, 0.0),
            }
        });
        solve(&devices, tight_options())
    }

    #[test]
    fn ebers_moll_npn_regions_and_pnp_polarity_match_analytic_values() {
        // Golden values are evaluated independently from the frozen Rev2
        // equations at the listed terminal biases and nominal Vt.
        let cases = [
            (
                "forward-active",
                0.7,
                -2.0,
                [
                    5.670294683540748e-5,
                    5.670294682520749e-7,
                    -5.726997630365956e-5,
                ],
            ),
            (
                "reverse-active",
                -2.0,
                0.7,
                [
                    -1.1340589367051497e-4,
                    5.670294683520648e-5,
                    5.670294683530849e-5,
                ],
            ),
            (
                "saturation",
                0.65,
                0.55,
                [
                    7.861131086512472e-6,
                    2.538282233688596e-7,
                    -8.114959309881333e-6,
                ],
            ),
            (
                "cutoff",
                -0.2,
                -0.3,
                [
                    1.0004200003292914e-16,
                    -1.009986438600722e-16,
                    9.566438271430482e-19,
                ],
            ),
        ];
        for (name, vbe, vbc, expected) in cases {
            let report = solve_bjt(false, vbe, vbc);
            let actual = report.bjt_terminal_currents[&id("Q1")];
            let got = [actual.collector_amps, actual.base_amps, actual.emitter_amps];
            for (measured, reference) in got.into_iter().zip(expected) {
                assert!(
                    (measured - reference).abs() <= reference.abs() * 2e-8 + 1e-22,
                    "{name}: measured {measured:.17e}, expected {reference:.17e}"
                );
            }
            assert!((actual.collector_amps + actual.base_amps + actual.emitter_amps).abs() < 1e-20);
            assert!((report.branch_currents[&id("VC")] + actual.collector_amps).abs() < 1e-18);
            assert!((report.branch_currents[&id("VB")] + actual.base_amps).abs() < 1e-18);
            assert!(report.diagnostics.max_kcl_residual_amps < 1e-18);
            assert!(report.diagnostics.ground_kcl_residual_amps.abs() < 1e-18);
            assert!(report.diagnostics.max_voltage_residual_volts < 1e-10);
        }

        let pnp = solve_bjt(true, 0.7, -2.0).bjt_terminal_currents[&id("Q1")];
        assert!((pnp.collector_amps + cases[0].3[0]).abs() < 2e-18);
        assert!((pnp.base_amps + cases[0].3[1]).abs() < 2e-18);
        assert!((pnp.emitter_amps + cases[0].3[2]).abs() < 2e-18);
        assert!((pnp.collector_amps + pnp.base_amps + pnp.emitter_amps).abs() < 1e-20);
        let pnp_reverse = solve_bjt(true, -2.0, 0.7).bjt_terminal_currents[&id("Q1")];
        assert!(
            (pnp_reverse.collector_amps + cases[1].3[0]).abs() < 1e-17,
            "pnp reverse {:?} vs NPN {:?}",
            pnp_reverse,
            cases[1].3
        );
        assert!((pnp_reverse.base_amps + cases[1].3[1]).abs() < 1e-17);
        assert!((pnp_reverse.emitter_amps + cases[1].3[2]).abs() < 1e-17);
        for index in [2, 3] {
            let (_, vbe, vbc, expected) = cases[index];
            let actual = solve_bjt(true, vbe, vbc).bjt_terminal_currents[&id("Q1")];
            for (measured, reference) in
                [actual.collector_amps, actual.base_amps, actual.emitter_amps]
                    .into_iter()
                    .zip(expected)
            {
                assert!((measured + reference).abs() <= reference.abs() * 2e-8 + 1e-22);
            }
        }
    }

    fn independent_ebers_moll_currents(
        model: EbersMollModel,
        pnp: bool,
        vc: f64,
        vb: f64,
        ve: f64,
    ) -> [f64; 3] {
        let s = if pnp { -1.0 } else { 1.0 };
        let f = (s * (vb - ve) / (model.forward_emission_coefficient * VT)).exp();
        let r = (s * (vb - vc) / (model.reverse_emission_coefficient * VT)).exp();
        let ic = s
            * (model.saturation_current_amps * (f - r)
                - (model.saturation_current_amps / model.reverse_beta) * (r - 1.0));
        let ib = s
            * ((model.saturation_current_amps / model.forward_beta) * (f - 1.0)
                + (model.saturation_current_amps / model.reverse_beta) * (r - 1.0));
        [ic, ib, -ic - ib]
    }

    #[test]
    fn ebers_moll_analytic_jacobian_matches_independent_finite_differences() {
        let model = bjt_model();
        for pnp in [false, true] {
            let point = if pnp {
                (-2.7, -0.7, 0.0)
            } else {
                (2.7, 0.7, 0.0)
            };
            let (currents, jacobian) =
                evaluate_bjt(&model, pnp, point.0, point.1, point.2).unwrap();
            let values = [point.0, point.1, point.2];
            for column in 0..3 {
                let step = 1e-6;
                let mut plus = values;
                let mut minus = values;
                plus[column] += step;
                minus[column] -= step;
                let f_plus = independent_ebers_moll_currents(model, pnp, plus[0], plus[1], plus[2]);
                let f_minus =
                    independent_ebers_moll_currents(model, pnp, minus[0], minus[1], minus[2]);
                for row in 0..3 {
                    let numeric = (f_plus[row] - f_minus[row]) / (2.0 * step);
                    let analytic = jacobian[row][column];
                    assert!(
                        (numeric - analytic).abs() <= analytic.abs() * 2e-6 + 1e-15,
                        "pnp={pnp} row={row} column={column}: numeric={numeric:e}, analytic={analytic:e}"
                    );
                }
            }
            assert!((currents[0] + currents[1] + currents[2]).abs() < 1e-20);
        }
    }

    #[test]
    fn mosfet_level1_regions_polarity_and_source_drain_reversal_match_analytic_values() {
        let cases = [
            ("nmos cutoff", false, 2.0, 0.5, 0.0, 0.0),
            ("nmos triode", false, 0.5, 3.0, 0.0, 1.75e-4),
            ("nmos saturation", false, 3.0, 3.0, 0.0, 4.0e-4),
            ("nmos reversed triode", false, 0.0, 2.5, 1.0, -2.0e-4),
            ("pmos cutoff", true, -3.0, -0.5, 0.0, 0.0),
            ("pmos saturation", true, -3.0, -3.0, 0.0, -4.0e-4),
            ("pmos reversed triode", true, 0.0, -2.5, -1.0, 2.0e-4),
        ];
        for (name, pmos, vd, vg, vs, expected_id) in cases {
            let report = solve_mosfet(pmos, vd, vg, vs);
            let actual = report.mosfet_terminal_currents[&id("M1")];
            assert!(
                (actual.drain_amps - expected_id).abs() < 1e-12,
                "{name}: {} vs {expected_id}",
                actual.drain_amps
            );
            assert_eq!(actual.gate_amps, 0.0);
            assert_eq!(actual.body_amps, 0.0);
            assert!((actual.drain_amps + actual.source_amps).abs() < 1e-15);
            assert!(report.diagnostics.max_kcl_residual_amps < 1e-12);
            assert!(report.diagnostics.ground_kcl_residual_amps.abs() < 1e-12);
            assert!(report.diagnostics.max_voltage_residual_volts < 1e-10);
            if pmos && name == "pmos saturation" {
                assert!(actual.drain_amps < 0.0);
            }
        }
    }

    #[test]
    fn nmos_level1_saturation_matches_independent_load_line_fixture() {
        let drain = net("drain");
        let supply = net("supply");
        let gate = net("gate");
        let report = solve(
            &[
                Device::VoltageSource {
                    id: id("VDD"),
                    positive: supply.clone(),
                    negative: NetId::Ground,
                    voltage: 5.0,
                },
                Device::VoltageSource {
                    id: id("VG"),
                    positive: gate.clone(),
                    negative: NetId::Ground,
                    voltage: 2.0,
                },
                Device::Resistor {
                    id: id("RD"),
                    positive: supply,
                    negative: drain.clone(),
                    resistance_ohms: 2000.0,
                },
                Device::MosfetN {
                    id: id("M1"),
                    drain: drain.clone(),
                    gate,
                    source: NetId::Ground,
                    body: NetId::Ground,
                    model: mosfet_model(false, 0.0),
                },
            ],
            tight_options(),
        )
        .unwrap();
        assert!((report.node_voltages[&drain] - 4.8).abs() < 1e-8);
        assert!((report.mosfet_terminal_currents[&id("M1")].drain_amps - 1e-4).abs() < 1e-10);
        assert!(report.diagnostics.max_kcl_residual_amps < 1e-10);
        assert!(report.diagnostics.max_voltage_residual_volts < 1e-10);
    }

    fn independent_mosfet_current(
        model: MosfetLevel1Model,
        pmos: bool,
        vd: f64,
        vg: f64,
        vs: f64,
    ) -> f64 {
        let polarity = if pmos { -1.0 } else { 1.0 };
        let vto = polarity * model.threshold_voltage;
        let vds = polarity * (vd - vs);
        let (vgs, magnitude_vds, direction) = if vds >= 0.0 {
            (polarity * (vg - vs), vds, 1.0)
        } else {
            (polarity * (vg - vd), -vds, -1.0)
        };
        let overdrive = vgs - vto;
        let beta = model.kp_amps_per_volt_squared * model.width_meters / model.length_meters;
        let channel_current = if overdrive <= 0.0 {
            0.0
        } else if magnitude_vds < overdrive {
            beta * (overdrive * magnitude_vds - magnitude_vds.powi(2) / 2.0)
                * (1.0 + model.lambda_per_volt * magnitude_vds)
        } else {
            beta / 2.0 * overdrive.powi(2) * (1.0 + model.lambda_per_volt * magnitude_vds)
        };
        polarity * direction * channel_current
    }

    #[test]
    fn mosfet_level1_jacobian_matches_independent_differences_away_from_corners() {
        let cases = [
            (false, 0.5, 3.0, 0.0, -0.3),
            (false, 2.8, 3.0, 0.0, 1.0),
            (false, 0.2, 2.5, 1.0, 0.4),
            (true, -0.5, -3.0, 0.0, 0.2),
            (true, -3.0, -3.0, 0.0, -0.7),
            (true, 0.0, -2.5, -1.0, 0.5),
        ];
        for (pmos, vd, vg, vs, vb) in cases {
            let model = mosfet_model(pmos, 0.03);
            let (currents, jacobian) = evaluate_mosfet(&model, pmos, vd, vg, vs, vb).unwrap();
            let values = [vd, vg, vs, vb];
            for column in 0..4 {
                let step = 1e-6;
                let mut plus = values;
                let mut minus = values;
                plus[column] += step;
                minus[column] -= step;
                let numeric = (independent_mosfet_current(model, pmos, plus[0], plus[1], plus[2])
                    - independent_mosfet_current(model, pmos, minus[0], minus[1], minus[2]))
                    / (2.0 * step);
                let analytic = jacobian[0][column];
                assert!(
                    (numeric - analytic).abs() <= analytic.abs() * 2e-6 + 1e-12,
                    "pmos={pmos} column={column}: numeric={numeric:e}, analytic={analytic:e}"
                );
            }
            assert!((currents[0] + currents[2]).abs() < 1e-18);
            assert_eq!(currents[1], 0.0);
            assert_eq!(currents[3], 0.0);
        }
    }

    #[test]
    fn classic_spice_jfet_regions_polarity_reversal_and_gate_junctions_match_analytic_values() {
        let cases = [
            ("NJF saturation", false, -1.0, 5.0, 1e-4),
            ("NJF linear", false, -1.0, 0.5, 7.5e-5),
            ("NJF cutoff", false, -3.0, 5.0, 0.0),
            ("NJF inverse linear", false, -1.8, -0.2, -1.2e-5),
            ("NJF inverse saturation", false, -2.3, -0.5, -4e-6),
            ("PJF saturation", true, -1.0, 5.0, 1e-4),
            ("PJF linear", true, -1.0, 0.5, 7.5e-5),
            ("PJF cutoff", true, -3.0, 5.0, 0.0),
            ("PJF inverse linear", true, -1.8, -0.2, -1.2e-5),
            ("PJF inverse saturation", true, -2.3, -0.5, -4e-6),
        ];
        for (name, pjf, vgs, vds, channel_reference) in cases {
            let sign = if pjf { -1.0 } else { 1.0 };
            let vgd = vgs - vds;
            let report = solve_jfet(pjf, vgs, vds).unwrap();
            let actual = report.jfet_terminal_currents[&id("J1")];
            let igs_norm = 1e-14 * ((vgs / VT).exp() - 1.0);
            let igd_norm = 1e-14 * ((vgd / VT).exp() - 1.0);
            let expected_drain = sign * (channel_reference - igd_norm);
            let expected_gate = sign * (igs_norm + igd_norm);
            let expected_source = sign * (-channel_reference - igs_norm);
            assert!(
                (actual.drain_amps - expected_drain).abs() < 2e-13,
                "{name}: drain {} expected {expected_drain}",
                actual.drain_amps
            );
            assert!((actual.gate_amps - expected_gate).abs() < 1e-18);
            assert!((actual.source_amps - expected_source).abs() < 2e-13);
            assert!((actual.gate_source_junction_amps - sign * igs_norm).abs() < 1e-18);
            assert!((actual.gate_drain_junction_amps - sign * igd_norm).abs() < 1e-18);
            assert!((actual.drain_amps + actual.gate_amps + actual.source_amps).abs() < 1e-18);
            assert!(actual.gate_source_junction_amps != 0.0);
            assert!(report.diagnostics.max_kcl_residual_amps < 1e-12);
            assert!(report.diagnostics.ground_kcl_residual_amps.abs() < 1e-12);
            assert!(report.diagnostics.max_voltage_residual_volts < 1e-10);
        }

        for pjf in [false, true] {
            let actual = solve_jfet(pjf, 0.2, 0.3).unwrap().jfet_terminal_currents[&id("J1")];
            assert!(actual.gate_source_junction_amps != 0.0);
            assert!(actual.gate_drain_junction_amps != 0.0);
            assert!(actual.gate_amps.is_finite() && actual.gate_amps != 0.0);
        }
    }

    #[test]
    fn extreme_forward_gate_drain_bias_reports_conditioning_error_without_clamping() {
        // Vgs=-3 V, Vds=-5 V gives Vgd=+2 V for NJF. The exact Shockley
        // junction current is enormous at nominal Vt and makes this circuit
        // numerically ill-conditioned; retain the pivot safeguard and report it.
        assert!(matches!(
            solve_jfet(false, -3.0, -5.0),
            Err(NonlinearError::Singular { .. })
        ));
    }

    fn independent_jfet_currents(
        model: JfetLevel1Model,
        pjf: bool,
        vd: f64,
        vg: f64,
        vs: f64,
    ) -> [f64; 3] {
        let polarity = if pjf { -1.0 } else { 1.0 };
        let vgs = polarity * (vg - vs);
        let vgd = polarity * (vg - vd);
        let vds = vgs - vgd;
        let vto = polarity * model.threshold_voltage;
        let channel = if vds >= 0.0 {
            let overdrive = vgs - vto;
            if overdrive <= 0.0 {
                0.0
            } else if overdrive <= vds {
                model.beta_amps_per_volt_squared
                    * (1.0 + model.lambda_per_volt * vds)
                    * overdrive.powi(2)
            } else {
                model.beta_amps_per_volt_squared
                    * (1.0 + model.lambda_per_volt * vds)
                    * vds
                    * (2.0 * overdrive - vds)
            }
        } else {
            let overdrive = vgd - vto;
            if overdrive <= 0.0 {
                0.0
            } else if overdrive <= -vds {
                -model.beta_amps_per_volt_squared
                    * (1.0 - model.lambda_per_volt * vds)
                    * overdrive.powi(2)
            } else {
                model.beta_amps_per_volt_squared
                    * (1.0 - model.lambda_per_volt * vds)
                    * vds
                    * (2.0 * overdrive + vds)
            }
        };
        let thermal = model.gate_emission_coefficient * VT;
        let igs = model.gate_saturation_current_amps * ((vgs / thermal).exp() - 1.0);
        let igd = model.gate_saturation_current_amps * ((vgd / thermal).exp() - 1.0);
        [
            polarity * (channel - igd),
            polarity * (igs + igd),
            polarity * (-channel - igs),
        ]
    }

    #[test]
    fn jfet_analytic_jacobians_match_independent_finite_differences_for_njf_and_pjf() {
        let points = [
            (false, -1.0, -0.5, 0.0), // normal linear
            (false, -1.0, 3.0, 0.0),  // normal saturation
            (false, -1.8, -0.2, 0.0), // inverse linear; Vgd=-1.6 V
            (false, -2.3, -0.5, 0.0), // inverse saturation; Vgd=-1.8 V
            (true, -1.0, 0.5, 0.0),   // PJF normal linear
            (true, -1.0, 3.0, 0.0),   // PJF normal saturation
            (true, -1.8, -0.2, 0.0),  // PJF inverse linear
            (true, -2.3, -0.5, 0.0),  // PJF inverse saturation
        ];
        for (pjf, vgs, vds, vs) in points {
            let sign = if pjf { -1.0 } else { 1.0 };
            let model = jfet_model(pjf, 0.025);
            let vg = vs + sign * vgs;
            let vd = vs + sign * vds;
            let (currents, jacobian, _, _) = evaluate_jfet(&model, pjf, vd, vg, vs).unwrap();
            let values = [vd, vg, vs];
            for column in 0..3 {
                let step = 1e-4;
                let mut plus = values;
                let mut minus = values;
                plus[column] += step;
                minus[column] -= step;
                let f_plus = independent_jfet_currents(model, pjf, plus[0], plus[1], plus[2]);
                let f_minus = independent_jfet_currents(model, pjf, minus[0], minus[1], minus[2]);
                for row in 0..3 {
                    let numeric = (f_plus[row] - f_minus[row]) / (2.0 * step);
                    let analytic = jacobian[row][column];
                    assert!(
                        (numeric - analytic).abs() <= analytic.abs() * 2e-5 + 1e-18,
                        "pjf={pjf} vgs={vgs} vds={vds} row={row} column={column}: numeric={numeric:e}, analytic={analytic:e}"
                    );
                }
            }
            assert!((currents[0] + currents[1] + currents[2]).abs() < 1e-18);
        }
    }

    #[test]
    fn residual_backtracking_rejects_an_overshooting_newton_step() {
        let evaluate = |x: &[f64]| {
            let voltage = x[0];
            Ok(Linearization {
                jacobian: vec![vec![2.0 * voltage]],
                residual: vec![voltage * voltage - 1.0],
                ground_kcl: 0.0,
                residual_limits: vec![1.0],
                ground_limit: 1.0,
                branch_currents: BTreeMap::new(),
                bjt_terminal_currents: BTreeMap::new(),
                mosfet_terminal_currents: BTreeMap::new(),
                jfet_terminal_currents: BTreeMap::new(),
            })
        };
        let initial = evaluate(&[0.1]).unwrap();
        let (accepted, evaluated) = damped_trial(evaluate, &initial, &[0.1], &[4.95], 1.0).unwrap();
        assert!((accepted[0] - 1.3375).abs() < 1e-12);
        assert!((evaluated.residual[0] - 0.788_906_25).abs() < 1e-12);
    }

    #[test]
    fn each_continuation_aid_runs_multiple_stages_then_verifies_original_clamp() {
        let (devices, out) = clamp();
        let methods = [
            AidOptions {
                gmin: Some(ConductanceSchedule {
                    start_siemens: 1e-3,
                    end_siemens: 1e-9,
                    stages: 4,
                }),
                ..AidOptions::default()
            },
            AidOptions {
                source_stepping: Some(SourceSchedule {
                    start_factor: 0.0,
                    stages: 4,
                }),
                ..AidOptions::default()
            },
            AidOptions {
                pseudo_transient: Some(ConductanceSchedule {
                    start_siemens: 1e-3,
                    end_siemens: 1e-9,
                    stages: 4,
                }),
                ..AidOptions::default()
            },
        ];
        for aids in methods {
            let report = solve_with_aids(&devices, tight_options(), aids).unwrap();
            assert_eq!(report.attempts.len(), 5);
            assert!(report.attempts[..4].iter().all(|attempt| attempt.converged));
            assert_eq!(report.attempts[4].kind, AidKind::PhysicalVerification);
            assert!(report.attempts[4].converged);
            assert!((report.operating_point.node_voltages[&out] - 0.6928878323821919).abs() < 1e-8);
            assert!(report.operating_point.diagnostics.max_kcl_residual_amps < 1e-10);
        }
    }

    #[test]
    fn source_stepping_scales_explicit_current_sources_and_verifies_full_current() {
        let node = net("n");
        let devices = vec![
            Device::Resistor {
                id: id("R1"),
                positive: node.clone(),
                negative: NetId::Ground,
                resistance_ohms: 1000.0,
            },
            Device::CurrentSource {
                id: id("I1"),
                positive: NetId::Ground,
                negative: node.clone(),
                amperes: 1e-3,
            },
        ];
        let report = solve_with_aids(
            &devices,
            tight_options(),
            AidOptions {
                source_stepping: Some(SourceSchedule {
                    start_factor: 0.0,
                    stages: 5,
                }),
                ..AidOptions::default()
            },
        )
        .unwrap();
        assert!((report.operating_point.node_voltages[&node] - 1.0).abs() < 1e-10);
        assert!((report.operating_point.branch_currents[&id("I1")] - 1e-3).abs() < 1e-12);
        let factors: Vec<_> = report.attempts[..5]
            .iter()
            .map(|attempt| attempt.parameter)
            .collect();
        assert_eq!(factors, vec![0.0, 0.25, 0.5, 0.75, 1.0]);
        assert!(report.attempts.iter().all(|attempt| attempt.converged));
    }

    #[test]
    fn aid_failure_is_traced_and_never_returns_a_continuation_state_as_physical() {
        let node = net("n");
        let devices = vec![
            Device::VoltageSource {
                id: id("V1"),
                positive: node.clone(),
                negative: NetId::Ground,
                voltage: 1.0,
            },
            Device::VoltageSource {
                id: id("V2"),
                positive: node,
                negative: NetId::Ground,
                voltage: 2.0,
            },
        ];
        let failure = solve_with_aids(
            &devices,
            tight_options(),
            AidOptions {
                source_stepping: Some(SourceSchedule {
                    start_factor: 0.0,
                    stages: 3,
                }),
                ..AidOptions::default()
            },
        )
        .unwrap_err();
        assert!(matches!(
            failure.last_error,
            NonlinearError::Singular { .. }
        ));
        assert_eq!(failure.attempts.len(), 1);
        assert_eq!(failure.attempts[0].kind, AidKind::SourceStepping);
        assert!(!failure.attempts[0].converged);
        assert!(!failure
            .attempts
            .iter()
            .any(|attempt| attempt.kind == AidKind::PhysicalVerification));
    }

    #[test]
    fn removing_successful_gmin_stages_exposes_original_floating_singularity() {
        let left = net("left");
        let right = net("right");
        let devices = vec![
            Device::Resistor {
                id: id("RFLOAT"),
                positive: left,
                negative: right,
                resistance_ohms: 1000.0,
            },
            Device::Resistor {
                id: id("RGROUND"),
                positive: NetId::Ground,
                negative: NetId::Ground,
                resistance_ohms: 1000.0,
            },
        ];
        let failure = solve_with_aids(
            &devices,
            tight_options(),
            AidOptions {
                gmin: Some(ConductanceSchedule {
                    start_siemens: 1e-3,
                    end_siemens: 1e-6,
                    stages: 3,
                }),
                ..AidOptions::default()
            },
        )
        .unwrap_err();
        assert!(matches!(
            failure.last_error,
            NonlinearError::Singular { .. }
        ));
        assert_eq!(failure.attempts.len(), 4);
        assert!(failure.attempts[..3]
            .iter()
            .all(|attempt| attempt.kind == AidKind::Gmin && attempt.converged));
        assert_eq!(failure.attempts[3].kind, AidKind::PhysicalVerification);
        assert!(!failure.attempts[3].converged);
    }

    #[test]
    fn asymmetric_cross_coupled_bjt_latch_selects_and_verifies_the_expected_branch() {
        let (devices, c1, c2) = cross_coupled_latch(true);
        let baseline = solve(&devices, tight_options()).unwrap();
        assert!(baseline.diagnostics.iterations > 60);
        assert!(baseline.node_voltages[&c1] < 1.5);
        assert!(baseline.node_voltages[&c2] > 3.5);
        let mut short = tight_options();
        short.max_iterations = 60;
        let no_aid = solve(&devices, short).unwrap_err();
        assert!(matches!(
            no_aid,
            NonlinearError::NoConvergence { diagnostics } if diagnostics.iterations == 60
        ));
        let strategies = [
            AidOptions {
                gmin: Some(ConductanceSchedule {
                    start_siemens: 1e-3,
                    end_siemens: 1e-9,
                    stages: 4,
                }),
                ..AidOptions::default()
            },
            AidOptions {
                source_stepping: Some(SourceSchedule {
                    start_factor: 0.0,
                    stages: 6,
                }),
                ..AidOptions::default()
            },
            AidOptions {
                pseudo_transient: Some(ConductanceSchedule {
                    start_siemens: 1e-4,
                    end_siemens: 1e-8,
                    stages: 4,
                }),
                ..AidOptions::default()
            },
            AidOptions {
                gmin: Some(ConductanceSchedule {
                    start_siemens: 1e-3,
                    end_siemens: 1e-9,
                    stages: 4,
                }),
                source_stepping: Some(SourceSchedule {
                    start_factor: 0.0,
                    stages: 6,
                }),
                pseudo_transient: Some(ConductanceSchedule {
                    start_siemens: 1e-4,
                    end_siemens: 1e-8,
                    stages: 4,
                }),
            },
        ];
        for aids in strategies {
            let report = solve_with_aids(&devices, short, aids).unwrap();
            let v_c1 = report.operating_point.node_voltages[&c1];
            let v_c2 = report.operating_point.node_voltages[&c2];
            // Captured ngspice-42 L1 Q1-selected reference; the native BJT
            // mapping caveat is documented, so these check the selected
            // operating branch/voltages, not full transistor equivalence.
            assert!((v_c1 - 0.02938068).abs() < 5e-5);
            assert!((v_c2 - 4.616612).abs() < 5e-5);
            assert!(v_c1 < 1.5, "Q1 selected on: Vc1={v_c1}");
            assert!(v_c2 > 3.5, "Q2 selected off: Vc2={v_c2}");
            assert!(report.attempts.iter().all(|attempt| {
                attempt.converged
                    && attempt.failure.is_none()
                    && attempt.diagnostics.as_ref().is_some_and(|diagnostics| {
                        diagnostics.iterations > 0
                            && diagnostics.max_kcl_residual_amps.is_finite()
                            && diagnostics.max_voltage_residual_volts.is_finite()
                    })
            }));
            assert_eq!(
                report.attempts.last().unwrap().kind,
                AidKind::PhysicalVerification
            );
            assert_eq!(report.attempts.last().unwrap().parameter, 0.0);
            assert!(report.operating_point.diagnostics.max_kcl_residual_amps < 1e-9);
            assert!(
                report
                    .operating_point
                    .diagnostics
                    .max_voltage_residual_volts
                    < 1e-9
            );
            assert!(report.attempts.len() > 2);
            let voltages = &report.operating_point.node_voltages;
            let b1 = net("B1");
            let b2 = net("B2");
            let c1_current =
                independent_ebers_moll_currents(bjt_model(), false, v_c1, voltages[&b1], 0.0);
            let c2_current =
                independent_ebers_moll_currents(bjt_model(), false, v_c2, voltages[&b2], 0.0);
            let kcl_c1 =
                (v_c1 - 5.0) / 10_000.0 + c1_current[0] + (v_c1 - voltages[&b2]) / 100_000.0;
            let kcl_b1 = (voltages[&b1] - v_c2) / 100_000.0
                + (voltages[&b1] - 5.0) / 10_000.0
                + c1_current[1];
            let kcl_c2 =
                (v_c2 - 5.0) / 10_000.0 + c2_current[0] + (v_c2 - voltages[&b1]) / 100_000.0;
            let kcl_b2 = (voltages[&b2] - v_c1) / 100_000.0 + c2_current[1];
            assert!(
                [kcl_c1, kcl_b1, kcl_c2, kcl_b2]
                    .iter()
                    .all(|residual| residual.abs() < 1e-9),
                "independent latch KCL: {kcl_c1:e}, {kcl_b1:e}, {kcl_c2:e}, {kcl_b2:e}"
            );
        }
    }

    #[test]
    fn opposite_latch_asymmetry_selects_the_other_stable_branch() {
        let (devices, c1, c2) = cross_coupled_latch(false);
        let mut options = tight_options();
        options.max_iterations = 60;
        let report = solve_with_aids(
            &devices,
            options,
            AidOptions {
                pseudo_transient: Some(ConductanceSchedule {
                    start_siemens: 1e-4,
                    end_siemens: 1e-8,
                    stages: 4,
                }),
                ..AidOptions::default()
            },
        )
        .unwrap();
        let v_c1 = report.operating_point.node_voltages[&c1];
        let v_c2 = report.operating_point.node_voltages[&c2];
        // Captured ngspice-42 L1 Q2-selected reference (see fixtures/ngspice42-op.txt).
        assert!((v_c1 - 4.616612).abs() < 5e-5);
        assert!((v_c2 - 0.02938068).abs() < 5e-5);
        assert!(v_c1 > 3.5, "Q1 selected off: Vc1={v_c1}");
        assert!(v_c2 < 1.5, "Q2 selected on: Vc2={v_c2}");
        let voltages = &report.operating_point.node_voltages;
        let q1 =
            independent_ebers_moll_currents(bjt_model(), false, v_c1, voltages[&net("B1")], 0.0);
        let q2 =
            independent_ebers_moll_currents(bjt_model(), false, v_c2, voltages[&net("B2")], 0.0);
        let independent_kcl = [
            (v_c1 - 5.0) / 10_000.0 + q1[0] + (v_c1 - voltages[&net("B2")]) / 100_000.0,
            (voltages[&net("B1")] - v_c2) / 100_000.0 + q1[1],
            (v_c2 - 5.0) / 10_000.0 + q2[0] + (v_c2 - voltages[&net("B1")]) / 100_000.0,
            (voltages[&net("B2")] - v_c1) / 100_000.0
                + (voltages[&net("B2")] - 5.0) / 10_000.0
                + q2[1],
        ];
        assert!(independent_kcl.iter().all(|r| r.abs() < 1e-9));
        assert_eq!(
            report.attempts.last().unwrap().kind,
            AidKind::PhysicalVerification
        );
        assert!(report.attempts.iter().all(|attempt| attempt.converged));
    }

    #[test]
    fn scaled_pivots_accept_small_units_and_reject_dimensionless_near_singularity() {
        let solution = scaled_gaussian(vec![vec![1e-30]], vec![2e-30]).unwrap();
        assert!((solution[0] - 2.0).abs() < 1e-15);

        let near = vec![vec![1.0, 1.0], vec![1.0, 1.0 + f64::EPSILON]];
        assert!(matches!(
            scaled_gaussian(near, vec![1.0, 1.0]),
            Err(NonlinearError::Singular { column: 1 })
        ));
    }

    #[test]
    fn initial_converged_low_conductance_has_finite_zero_update_diagnostics() {
        let a = net("low_g");
        let report = solve(
            &[Device::Resistor {
                id: id("R1"),
                positive: a.clone(),
                negative: NetId::Ground,
                resistance_ohms: 1e30,
            }],
            Options::default(),
        )
        .unwrap();
        assert_eq!(report.node_voltages[&a], 0.0);
        assert_eq!(report.diagnostics.max_voltage_update_volts, 0.0);
        assert_eq!(report.diagnostics.max_current_update_amps, 0.0);
        assert!(report.diagnostics.max_kcl_residual_amps.is_finite());
        assert!(report.diagnostics.ground_kcl_residual_amps.is_finite());

        let source_node = net("source_node");
        let driven = solve(
            &[
                Device::VoltageSource {
                    id: id("V1"),
                    positive: source_node.clone(),
                    negative: NetId::Ground,
                    voltage: 1.0,
                },
                Device::Resistor {
                    id: id("R1"),
                    positive: source_node.clone(),
                    negative: NetId::Ground,
                    resistance_ohms: 1e30,
                },
            ],
            Options::default(),
        )
        .unwrap();
        assert!((driven.node_voltages[&source_node] - 1.0).abs() < 1e-12);
        assert!((driven.branch_currents[&id("V1")] + 1e-30).abs() < 1e-42);
    }

    #[test]
    fn ngspice42_defensible_operating_points_match_captured_reference_table() {
        // References are copied from the ngspice-42 batch log in
        // tests/fixtures/ngspice42-op.txt. 5e-5 V / 1e-8 A absolute floors
        // cover printed-log truncation; relative tolerance is 2e-5.
        // MOS1 is the channel-only Level-1 boundary (body tied to source);
        // diode comparison allows ngspice's model/temp constants to differ
        // slightly from the explicitly pinned Neocicu thermal voltage.
        let supply = net("ref_supply");
        let output = net("ref_output");
        let diode_case = vec![
            Device::VoltageSource {
                id: id("ref_v1"),
                positive: supply.clone(),
                negative: NetId::Ground,
                voltage: 5.0,
            },
            Device::Resistor {
                id: id("ref_r1"),
                positive: supply,
                negative: output.clone(),
                resistance_ohms: 1_000.0,
            },
            diode("ref_d1", output.clone(), NetId::Ground),
        ];

        let dd = net("ref_dd");
        let d = net("ref_d");
        let g = net("ref_g");
        let nmos = vec![
            Device::VoltageSource {
                id: id("ref_vdd"),
                positive: dd.clone(),
                negative: NetId::Ground,
                voltage: 5.0,
            },
            Device::Resistor {
                id: id("ref_rg"),
                positive: dd.clone(),
                negative: g.clone(),
                resistance_ohms: 1e6,
            },
            Device::Resistor {
                id: id("ref_rd"),
                positive: dd.clone(),
                negative: d.clone(),
                resistance_ohms: 10e3,
            },
            Device::MosfetN {
                id: id("ref_mn"),
                drain: d.clone(),
                gate: g.clone(),
                source: NetId::Ground,
                body: NetId::Ground,
                model: mosfet_model(false, 0.0),
            },
        ];

        let ddp = net("ref_ddp");
        let dp = net("ref_dp");
        let gp = net("ref_gp");
        let pmos = vec![
            Device::VoltageSource {
                id: id("ref_vddp"),
                positive: ddp.clone(),
                negative: NetId::Ground,
                voltage: 5.0,
            },
            Device::Resistor {
                id: id("ref_rgp"),
                positive: gp.clone(),
                negative: NetId::Ground,
                resistance_ohms: 1e6,
            },
            Device::Resistor {
                id: id("ref_rdp"),
                positive: dp.clone(),
                negative: NetId::Ground,
                resistance_ohms: 10e3,
            },
            Device::MosfetP {
                id: id("ref_mp"),
                drain: dp.clone(),
                gate: gp.clone(),
                source: ddp.clone(),
                body: ddp,
                model: mosfet_model(true, 0.0),
            },
        ];

        let cases = [
            ("D1 diode clamp V(out)", diode_case, output, 0.6928910),
            ("M1 NMOS Level-1 V(d)", nmos, d, 0.5948752),
            ("M2 PMOS Level-1 V(d)", pmos, dp, 4.405125),
        ];
        for (label, devices, observed, reference) in cases {
            let report = solve(&devices, tight_options())
                .unwrap_or_else(|error| panic!("{label}: solve failed: {error:?}"));
            let actual = report.node_voltages[&observed];
            let error = (actual - reference).abs();
            let tolerance = 5e-5_f64.max(2e-5 * reference.abs());
            assert!(
                error <= tolerance,
                "{label}: actual={actual:.12e}, ngspice-42={reference:.12e}, error={error:.3e}, tolerance={tolerance:.3e}"
            );
        }
    }

    #[test]
    fn rejects_invalid_config_model_and_nonzero_series_resistance_by_field() {
        let (devices, _) = clamp();
        assert_eq!(
            solve(
                &devices,
                Options {
                    max_iterations: 0,
                    ..Options::default()
                }
            ),
            Err(NonlinearError::InvalidConfig {
                field: "max_iterations"
            })
        );
        let bad = vec![diode("D1", net("a"), NetId::Ground)];
        let mut bad = bad;
        if let Device::Diode { model, .. } = &mut bad[0] {
            model.saturation_current_amps = 0.0;
        }
        assert_eq!(
            solve(&bad, Options::default()),
            Err(NonlinearError::InvalidModel {
                component: id("D1"),
                field: "saturation_current_amps"
            })
        );
        let mut bad_bjt = vec![Device::BjtNpn {
            id: id("Q1"),
            collector: net("c"),
            base: net("b"),
            emitter: NetId::Ground,
            model: bjt_model(),
        }];
        if let Device::BjtNpn { model, .. } = &mut bad_bjt[0] {
            model.forward_beta = 0.0;
        }
        assert_eq!(
            solve(&bad_bjt, Options::default()),
            Err(NonlinearError::InvalidModel {
                component: id("Q1"),
                field: "forward_beta"
            })
        );
        let mut bad_mos = vec![Device::MosfetN {
            id: id("M1"),
            drain: net("d"),
            gate: net("g"),
            source: net("s"),
            body: NetId::Ground,
            model: mosfet_model(false, 0.0),
        }];
        if let Device::MosfetN { model, .. } = &mut bad_mos[0] {
            model.length_meters = 0.0;
        }
        assert_eq!(
            solve(&bad_mos, Options::default()),
            Err(NonlinearError::InvalidModel {
                component: id("M1"),
                field: "length_meters"
            })
        );
        let mut rs = vec![diode("D1", net("a"), NetId::Ground)];
        if let Device::Diode { model, .. } = &mut rs[0] {
            model.series_resistance_ohms = -1.0;
        }
        assert_eq!(
            solve(&rs, Options::default()),
            Err(NonlinearError::InvalidModel {
                component: id("D1"),
                field: "series_resistance_ohms"
            })
        );
    }

    #[test]
    fn diode_series_resistance_preserves_shockley_current_and_terminal_kcl() {
        let model = DiodeModel {
            saturation_current_amps: 1e-14,
            emission_coefficient: 1.0,
            series_resistance_ohms: 25.0,
        };
        for junction_volts in [-0.1, 0.62] {
            let ratio = junction_volts / VT;
            let expected_current = model.saturation_current_amps * ratio.exp_m1();
            let expected_junction_slope = model.saturation_current_amps * ratio.exp() / VT;
            let voltage = junction_volts + model.series_resistance_ohms * expected_current;
            let expected_slope = expected_junction_slope
                / (1.0 + model.series_resistance_ohms * expected_junction_slope);
            let (current, slope) = evaluate_diode(&model, voltage).unwrap();
            assert!((current - expected_current).abs() <= expected_current.abs() * 1e-10);
            assert!((slope - expected_slope).abs() <= expected_slope * 1e-10);

            let terminal = net("biased");
            let devices = [
                Device::VoltageSource {
                    id: id("V1"),
                    positive: terminal.clone(),
                    negative: NetId::Ground,
                    voltage,
                },
                Device::Diode {
                    id: id("D1"),
                    anode: terminal,
                    cathode: NetId::Ground,
                    model,
                },
            ];
            let report = solve(&devices, tight_options()).unwrap();
            let diode_current = report.branch_currents[&id("D1")];
            let voltage_source_current = report.branch_currents[&id("V1")];
            assert!((diode_current - expected_current).abs() <= 1e-12);
            assert!((diode_current + voltage_source_current).abs() <= 1e-12);
        }
    }

    #[test]
    fn mosfet_and_jfet_threshold_signs_must_match_declared_polarity() {
        let cases = [
            Device::MosfetN {
                id: id("MN"),
                drain: net("dn"),
                gate: net("gn"),
                source: net("sn"),
                body: NetId::Ground,
                model: MosfetLevel1Model {
                    threshold_voltage: -1.0,
                    ..mosfet_model(false, 0.0)
                },
            },
            Device::MosfetP {
                id: id("MP"),
                drain: net("dp"),
                gate: net("gp"),
                source: net("sp"),
                body: NetId::Ground,
                model: MosfetLevel1Model {
                    threshold_voltage: 1.0,
                    ..mosfet_model(true, 0.0)
                },
            },
            Device::JfetN {
                id: id("JN"),
                drain: net("djn"),
                gate: net("gjn"),
                source: net("sjn"),
                model: JfetLevel1Model {
                    threshold_voltage: 2.0,
                    ..jfet_model(false, 0.0)
                },
            },
            Device::JfetP {
                id: id("JP"),
                drain: net("djp"),
                gate: net("gjp"),
                source: net("sjp"),
                model: JfetLevel1Model {
                    threshold_voltage: -2.0,
                    ..jfet_model(true, 0.0)
                },
            },
        ];
        for device in cases {
            let component = match &device {
                Device::MosfetN { id, .. }
                | Device::MosfetP { id, .. }
                | Device::JfetN { id, .. }
                | Device::JfetP { id, .. } => id.clone(),
                _ => unreachable!(),
            };
            let result = solve(&[device], Options::default());
            assert_eq!(
                result,
                Err(NonlinearError::InvalidModel {
                    component,
                    field: "threshold_voltage"
                })
            );
        }
    }

    #[test]
    fn reports_missing_ground_singular_and_nonconvergence() {
        let floating = vec![Device::Resistor {
            id: id("R1"),
            positive: net("a"),
            negative: net("b"),
            resistance_ohms: 1000.0,
        }];
        assert_eq!(
            solve(&floating, Options::default()),
            Err(NonlinearError::MissingGround)
        );
        let singular = vec![
            Device::Resistor {
                id: id("R1"),
                positive: net("a"),
                negative: NetId::Ground,
                resistance_ohms: 1000.0,
            },
            Device::Resistor {
                id: id("R2"),
                positive: net("b"),
                negative: net("c"),
                resistance_ohms: 1000.0,
            },
        ];
        let singular_result = solve(&singular, Options::default());
        assert!(
            matches!(singular_result, Err(NonlinearError::Singular { .. })),
            "{singular_result:?}"
        );
        let (devices, _) = clamp();
        match solve(
            &devices,
            Options {
                max_iterations: 1,
                ..tight_options()
            },
        ) {
            Err(NonlinearError::NoConvergence { diagnostics }) => {
                assert_eq!(diagnostics.iterations, 1);
                assert!(diagnostics.max_voltage_residual_volts > 0.0);
                assert!(diagnostics.max_voltage_update_volts > 0.0);
            }
            other => panic!("expected structured non-convergence, got {other:?}"),
        }
    }
}
