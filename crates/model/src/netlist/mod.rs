//! Extract electrical nets from a logical schematic graph. No geometry,
//! electrical rules checking, parameter evaluation, or file I/O.
//!
//! A [`Sheet`] has component pins, declared junctions and ports, wires, and
//! optional [`NetDeclaration`]s. Wires connect their endpoints transitively.
//! A declaration also connects all its endpoints (so a named connection
//! need not be physically drawn). Wire-only groups are implicit nets.
//! Names are display labels, not connectivity keys; disconnected declarations
//! can have the same name. A component's pins are independent terminals even
//! when they belong to the same component.
//!
//! # Flattening contract
//!
//! [`Design::flatten`] expands the root and all reachable sheet instances.
//! A parent links to a child's port via [`Endpoint::ChildPort`]; that endpoint
//! and the child's local port are exactly the same node. Unused ports, junctions,
//! and pins create no net. Local IDs are case-sensitive; instance paths are
//! sequences of IDs, not concatenated strings. Each instance has independent
//! local nets except where ports link them or declarations mark global ground.
//!
//! Ground is opt-in: all grounded declarations join one [`NetId::Ground`]
//! (display name `0`); naming a signal `GND` or `0` does not ground it.
//! Without a ground declaration there is no ground net. Each group preserves
//! all its declarations. The smallest scoped declaration ID supplies the
//! explicit ID; the first named declaration in that order supplies the
//! display name. For an implicit net the smallest scoped node supplies the
//! ID, and the net has no name. IDs and output ordering do not depend on
//! traversal, wire order/direction, pin order, or display-name edits. Implicit
//! IDs (and canonical IDs when merging explicit nets) can change with topology.
//!
//! Class overrides apply to the whole connected group. Different overrides
//! in one group are an error; with none, a group with ground or a power pin
//! is [`NetClass::Power`], and all other groups are [`NetClass::Signal`].
//!
//! # Consumers
//!
//! Solvers can iterate [`FlatNetlist::components`] for instances and model
//! references, use [`FlatNetlist::net_for_pin`] to map terminals to net IDs,
//! and assign their own dense node indices (reserving reference node zero
//! for [`NetId::Ground`]). A missing pin mapping means unconnected, not
//! grounded. Groups may have no component pins (e.g. a junction-only wire).
//! Missing ground is not an extraction error; the solver decides whether
//! its analysis requires it.
//!
//! Persistence should store the source graph, including stable component,
//! pin, sheet, instance, port, junction and declaration IDs, plus classes,
//! labels, and ground markers. Recompute the flattened view on load; neither
//! it nor generated IDs are a versioned persistence format.
//!
//! ```
//! use neocicu_model::netlist::{Design, Endpoint, NetDeclaration, NetId, Scoped, Sheet};
//! use neocicu_model::{Component, ComponentKind, Pin, PinKind};
//!
//! let mut sheet = Sheet::default();
//! sheet.model.add(
//!     Component::new("R1", ComponentKind::Resistor, "1k")
//!         .with_id("resistor")
//!         .with_pin(Pin::new("return", PinKind::Passive)),
//! );
//! sheet.nets.insert("reference".into(), NetDeclaration {
//!     endpoints: vec![Endpoint::pin("resistor", "return")],
//!     ground: true,
//!     ..NetDeclaration::default()
//! });
//! let mut design = Design::default();
//! design.sheets.insert("main".into(), sheet);
//! let flat = design.flatten("main")?;
//! let resistor = Scoped { path: vec![], local: "resistor".into() };
//! assert_eq!(flat.net_for_pin(&resistor, &"return".into()), Some(&NetId::Ground));
//! # Ok::<(), neocicu_model::netlist::NetlistError>(())
//! ```

mod extract;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{Component, ComponentId, Model, PinId};

/// A reusable sheet definition. Keys in each collection are local IDs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sheet {
    pub model: Model,
    pub junctions: BTreeSet<String>,
    pub ports: BTreeSet<String>,
    /// Maps each local instance ID to its sheet definition ID.
    pub instances: BTreeMap<String, String>,
    pub wires: Vec<Wire>,
    pub nets: BTreeMap<String, NetDeclaration>,
}

/// Source hierarchy with sheets keyed by definition ID.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Design {
    pub sheets: BTreeMap<String, Sheet>,
    /// IDs permitted in [`NetClass::Custom`]. Rules for custom classes
    /// (such as routing constraints) are outside the connectivity contract.
    pub custom_classes: BTreeSet<String>,
}

impl Design {
    /// Extract and flatten the hierarchy reached from `root`.
    ///
    /// Returns the first [`NetlistError`] rather than a partial netlist.
    /// Unused sheet definitions are not validated. Component/pin identities
    /// are checked independently of the component schema's other fields.
    pub fn flatten(&self, root: &str) -> Result<FlatNetlist<'_>, NetlistError> {
        extract::flatten(self, root)
    }
}

/// An endpoint inside its definition. Pin references use the T-110 IDs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Terminal {
    Pin { component: ComponentId, pin: PinId },
    Junction(String),
    Port(String),
}

/// An electrical endpoint as seen by a sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Endpoint {
    Local(Terminal),
    ChildPort { instance: String, port: String },
}

impl Endpoint {
    pub fn pin(component: impl Into<ComponentId>, pin: impl Into<PinId>) -> Self {
        Self::Local(Terminal::Pin {
            component: component.into(),
            pin: pin.into(),
        })
    }
}

impl From<Terminal> for Endpoint {
    fn from(terminal: Terminal) -> Self {
        Self::Local(terminal)
    }
}

/// Undirected connection. Repeated or reversed wires are harmless.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wire(pub Endpoint, pub Endpoint);

/// Explicit connection and metadata. At least one endpoint is required.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetDeclaration {
    pub endpoints: Vec<Endpoint>,
    pub name: Option<String>,
    pub class: Option<NetClass>,
    pub ground: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetClass {
    Signal,
    Power,
    Custom(String),
}

/// Stable local identity qualified by the instance path from the given root.
/// The root path is empty; the root definition ID is not a path segment.
/// Ordering compares path segments lexicographically, then the local ID.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Scoped<T> {
    pub path: Vec<String>,
    pub local: T,
}

pub type Node = Scoped<Terminal>;
pub type ComponentRef = Scoped<ComponentId>;
pub type NetRef = Scoped<String>;

/// Canonical electrical identity, unique within a flattened design.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum NetId {
    Ground,
    Explicit(NetRef),
    Implicit(Node),
}

/// A connected component of the electrical graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Net {
    pub name: Option<String>,
    pub class: NetClass,
    pub nodes: BTreeSet<Node>,
    /// Every contributing explicit declaration and its optional display name.
    pub declarations: BTreeMap<NetRef, Option<String>>,
}

/// Read-only extraction result borrowing the source component instances.
#[derive(Debug, PartialEq)]
pub struct FlatNetlist<'a> {
    components: BTreeMap<ComponentRef, &'a Component>,
    nets: BTreeMap<NetId, Net>,
    node_nets: BTreeMap<Node, NetId>,
}

impl<'a> FlatNetlist<'a> {
    pub fn components(&self) -> &BTreeMap<ComponentRef, &'a Component> {
        &self.components
    }

    pub fn nets(&self) -> &BTreeMap<NetId, Net> {
        &self.nets
    }

    pub fn net_at(&self, node: &Node) -> Option<&NetId> {
        self.node_nets.get(node)
    }

    /// Look up a connected terminal by scoped component ID and stable pin ID.
    pub fn net_for_pin(&self, component: &ComponentRef, pin: &PinId) -> Option<&NetId> {
        self.net_at(&Scoped {
            path: component.path.clone(),
            local: Terminal::Pin {
                component: component.local.clone(),
                pin: pin.clone(),
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("instance path {path:?}: {kind}")]
pub struct NetlistError {
    pub path: Vec<String>,
    pub kind: ErrorKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum ErrorKind {
    #[error("unknown sheet definition {0:?}")]
    UnknownSheet(String),
    #[error("recursive instance of sheet definition {0:?}")]
    RecursiveSheet(String),
    #[error("{0} ID must not be blank")]
    BlankId(&'static str),
    #[error("duplicate component ID {0:?}")]
    DuplicateComponent(ComponentId),
    #[error("invalid or duplicate pin ID {pin:?} on component {component:?}")]
    InvalidPinId { component: ComponentId, pin: PinId },
    #[error("invalid endpoint {endpoint:?}: {problem}")]
    InvalidEndpoint {
        endpoint: Endpoint,
        problem: EndpointProblem,
    },
    #[error("net declaration {0:?} has no endpoints")]
    EmptyNet(String),
    #[error("net declaration {net:?} uses unknown custom class {class:?}")]
    UnknownClass { net: String, class: String },
    #[error("net declaration {net:?} specifies {second:?}, conflicting with {first:?}")]
    ConflictingClasses {
        net: String,
        first: NetClass,
        second: NetClass,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum EndpointProblem {
    #[error("unknown component")]
    UnknownComponent,
    #[error("unknown pin")]
    UnknownPin,
    #[error("no-connect pin is wired")]
    NoConnectPin,
    #[error("unknown junction")]
    UnknownJunction,
    #[error("unknown port")]
    UnknownPort,
    #[error("unknown child instance")]
    UnknownInstance,
    #[error("unknown port on the child instance")]
    UnknownChildPort,
}
