//! [`ComponentKind`]: stable serde vocabulary for kinds of circuit elements.

use serde::{Deserialize, Serialize};

/// Kinds of circuit elements.
///
/// The wire vocabulary is **serde-stable**: variant names are serialized in
/// `snake_case` (e.g. `bjt_npn`, `op_amp`). The enum is
/// `#[non_exhaustive]`, and unknown serde variant names deserialize to
/// [`ComponentKind::Other`] instead of failing, so new kinds can be added in
/// later schema versions without breaking readers of this crate. `Other`
/// plus the typed reference fields on [`crate::Component`] cover kinds this
/// scaffold does not model yet; no third-party catalog is embedded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ComponentKind {
    /// Fixed or variable resistor.
    Resistor,
    /// Capacitor.
    Capacitor,
    /// Inductor.
    Inductor,
    /// Independent voltage source.
    VoltageSource,
    /// Independent current source.
    CurrentSource,
    /// Diode (semiconductor junction).
    Diode,
    /// Bipolar junction transistor, NPN polarity.
    BjtNpn,
    /// Bipolar junction transistor, PNP polarity.
    BjtPnp,
    /// MOS field-effect transistor, N-channel.
    MosfetN,
    /// MOS field-effect transistor, P-channel.
    MosfetP,
    /// Operational amplifier.
    OpAmp,
    /// Microcontroller / MCU.
    Microcontroller,
    /// Digital logic gate.
    LogicGate,
    /// Electrical connector.
    Connector,
    /// Anything not covered by a dedicated variant. Also the serde fallback
    /// for unknown variant names on read.
    #[default]
    #[serde(other)]
    Other,
}

impl ComponentKind {
    /// Stable serde name of this kind (matches the serialized form).
    pub fn serde_name(self) -> &'static str {
        match self {
            Self::Resistor => "resistor",
            Self::Capacitor => "capacitor",
            Self::Inductor => "inductor",
            Self::VoltageSource => "voltage_source",
            Self::CurrentSource => "current_source",
            Self::Diode => "diode",
            Self::BjtNpn => "bjt_npn",
            Self::BjtPnp => "bjt_pnp",
            Self::MosfetN => "mosfet_n",
            Self::MosfetP => "mosfet_p",
            Self::OpAmp => "op_amp",
            Self::Microcontroller => "microcontroller",
            Self::LogicGate => "logic_gate",
            Self::Connector => "connector",
            Self::Other => "other",
        }
    }
}
